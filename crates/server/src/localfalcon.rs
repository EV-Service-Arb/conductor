//! LocalFalcon's locations, each a Google place id: a file out of it read into where each lands among the
//! caller's GBPs, and theirs written as its bulk "By Place ID" upload takes them. Its API's `/v1/locations`
//! items carry the same fields as [`Location`].

use axum::{Extension, Json, extract::State, http::Method};
use ev_lib::api::{Body, JsonSchema, Params, Refusal};
use sa_panel::{Panel, gmbs::Landing};
use serde::{Deserialize, Serialize};

use crate::{
	api::{ApiResult, Code, Format, Payload},
	gmbs::gmb_ids,
	http::{ApiRoute, USER},
	signin::Caller,
};

pub(crate) fn routes() -> Vec<ApiRoute> {
	vec![
		ApiRoute::new(Method::GET, "/gmbs/localfalcon", USER, export),
		ApiRoute::new(Method::POST, "/gmbs/localfalcon/read", USER, read),
	]
}

/// A LocalFalcon location, by its API's field names.
#[derive(Deserialize)]
struct Location {
	place_id: String,
	#[serde(alias = "business_name")] // its reports' column
	name: Option<String>,
	address: Option<String>,
}

/// A CSV whose header names a place id column (`place_id`, "Place ID"), else a place id a line; a place
/// once, the first row naming it.
fn locations(file: &str) -> Result<Vec<Location>, csv::Error> {
	let file = file.trim_start_matches('\u{feff}'); // a spreadsheet's byte order mark
	let named = |cell: &str| cell.to_lowercase().replace([' ', '-'], "_");
	let mut csv = csv::ReaderBuilder::new().flexible(true).trim(csv::Trim::All).from_reader(file.as_bytes());
	let header: csv::StringRecord = csv.headers()?.iter().map(named).collect();
	let read: Vec<Location> = if header.iter().any(|c| c == "place_id") {
		csv.set_headers(header);
		csv.deserialize().collect::<Result<_, _>>()?
	} else {
		file.lines()
			.map(str::trim)
			.filter(|l| !l.is_empty())
			.map(|l| Location {
				place_id: l.to_owned(),
				name: None,
				address: None,
			})
			.collect()
	};
	let mut seen = std::collections::HashSet::new();
	Ok(read.into_iter().filter(|l| seen.insert(l.place_id.clone())).collect())
}

/// One place id a line.
struct Csv;

impl Format for Csv {
	const CACHE: &'static str = "no-store";
	const DESCRIPTION: &'static str = "A place id a line.";
	const MIME: &'static str = "text/csv; charset=utf-8";
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Export {
	/// The GBPs, comma-separated.
	gmbs: String,
}

/// The GBPs' place ids, a line each, as LocalFalcon's bulk "By Place ID" upload takes them; one without
/// a place left out. 404 one not the caller's.
async fn export(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Params(q): Params<Export>) -> ApiResult<Payload<Csv>> {
	let (_, gmbs) = panel.gmails(caller.user_id).await?;
	let mut file = String::new();
	for id in gmb_ids(&q.gmbs)? {
		let gmb = gmbs.iter().find(|b| b.id == id).ok_or_else(|| Refusal::new(Code::NotFound, "not found"))?;
		if let Some(place) = &gmb.place_id {
			file.push_str(place);
			file.push('\n');
		}
	}
	Ok(Payload(file.into_bytes(), Csv))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "LocalFalconFile")]
struct File {
	/// The text of a file out of LocalFalcon.
	file: String,
}

/// A location of a LocalFalcon file, and what it lands as.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "LocalFalconRow")]
struct RowDto {
	place_id: String,
	/// As the file names it.
	name: Option<String>,
	address: Option<String>,
	landing: Landing,
}

/// `POST /gmbs/localfalcon/read`.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "LocalFalconRead")]
struct ReadDto {
	rows: Vec<RowDto>,
}

/// What a LocalFalcon file's locations land as among the caller's GBPs, in its order, a place once: a CSV
/// whose header names a place id column (`place_id`, "Place ID"), else a place id a line. Writes nothing
/// and asks Places nothing. 400 a CSV that does not parse.
async fn read(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Body(File { file }): Body<File>) -> ApiResult<Json<ReadDto>> {
	let read = locations(&file).map_err(|e| Refusal::new(Code::BadRequest, format!("not a CSV LocalFalcon wrote: {e}")))?;
	let places: Vec<&str> = read.iter().map(|l| l.place_id.as_str()).collect();
	let landing = panel.landing(caller.user_id, &places).await?;
	Ok(Json(ReadDto {
		rows: read
			.into_iter()
			.zip(landing)
			.map(|(l, landing)| RowDto {
				place_id: l.place_id,
				name: l.name,
				address: l.address,
				landing,
			})
			.collect(),
	}))
}
