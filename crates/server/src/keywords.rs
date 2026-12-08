//! Keywords worth a GBP's tracking, and how often each is searched, bought of DataForSEO's Google Ads
//! data on the conductor's account, each task charged to the caller as it is bought (none held is
//! asked again).
//!
//! ```text
//! POST /keywords/ideas ─── seeds (a category's terms) ─▶ keywords_for_keywords ─▶ ideas, each with why
//! POST /keywords/volumes ── terms ─▶ search_volume ─▶ each term's monthly searches
//! ```
//! Both read Google Ads at a point (a GBP's pin), which DataForSEO answers for the country it is in.

use axum::{Json, extract::State, http::Method};
use ev_lib::api::{Body, JsonSchema, Refusal};
use sa_wire::prices::{DataForSeoTask, Spends};
use serde::{Deserialize, Serialize};

use crate::{
	api::{ApiResult, Code},
	http::{ApiRoute, ApiState, USER},
	placement::connected,
	signin::Caller,
};

const IDEAS: &str = "https://api.dataforseo.com/v3/keywords_data/google_ads/keywords_for_keywords/live";
const VOLUMES: &str = "https://api.dataforseo.com/v3/keywords_data/google_ads/search_volume/live";
/// Of keywords_for_keywords' seeds.
const MAX_SEEDS: usize = 20;
/// Of search_volume's terms.
const MAX_TERMS: usize = 1000;
/// Ideas handed back, most searched first.
const IDEAS_KEPT: usize = 40;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "KeywordsIn")]
pub(crate) struct KeywordsIn {
	keywords: Vec<String>,
	/// Where they are searched: DataForSEO answers for its country.
	at: sa_core::geo::LatLng,
	/// ISO 639-1, as they are written.
	language: String,
}

/// A keyword and how often it is searched a month in the GBP's country; none where Google Ads gives none.
#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "KeywordVolume")]
pub(crate) struct VolumeDto {
	keyword: String,
	volume: Option<u64>,
	/// Advertisers' competition for it, 0–100.
	competition: Option<u8>,
}

#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "KeywordIdea")]
pub(crate) struct IdeaDto {
	#[serde(flatten)]
	of: VolumeDto,
	/// Why it is offered, as a person reads it.
	why: String,
}

#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "KeywordIdeas")]
pub(crate) struct IdeasDto {
	ideas: Vec<IdeaDto>,
	/// Tokens charged for them now; none when held already.
	charged: Option<i64>,
}

#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "KeywordVolumes")]
pub(crate) struct VolumesDto {
	volumes: Vec<VolumeDto>,
	charged: Option<i64>,
}

pub(crate) fn routes() -> Vec<ApiRoute> {
	use Method as M;
	vec![
		ApiRoute::new(M::POST, "/keywords/ideas", USER, keyword_ideas),
		ApiRoute::new(M::POST, "/keywords/volumes", USER, keyword_volumes),
	]
}

/// Keywords searched like the seeds (a category's terms, say) where `at` is, most searched first, each
/// with why; one task of DataForSEO's, charged unless held.
///
/// 400 no seed, or more than 20, or a language not a two-letter code; 503 no DataForSEO account.
async fn keyword_ideas(Spends(caller, _): Spends<DataForSeoTask, Caller>, State(s): State<ApiState>, Body(b): Body<KeywordsIn>) -> ApiResult<Json<IdeasDto>> {
	if b.keywords.is_empty() || b.keywords.len() > MAX_SEEDS {
		return Err(Refusal::new(Code::BadRequest, format!("{} seeds: ideas grow from 1 to {MAX_SEEDS}", b.keywords.len())));
	}
	let body = task(&b)?;
	let seeds = b.keywords;
	let (answer, charged) = buy(&s, caller.user_id, DataForSeoTask::KeywordsForKeywords, IDEAS, &body, "Keyword ideas").await?;
	let mut ideas: Vec<VolumeDto> = items(&answer).into_iter().filter(|v| !seeds.iter().any(|x| x.eq_ignore_ascii_case(&v.keyword))).collect();
	ideas.sort_by(|a, b| b.volume.cmp(&a.volume).then_with(|| a.keyword.cmp(&b.keyword)));
	ideas.truncate(IDEAS_KEPT);
	let why = format!("Google Ads relates it to {}", seeds.join(", "));
	Ok(Json(IdeasDto {
		ideas: ideas.into_iter().map(|of| IdeaDto { of, why: why.clone() }).collect(),
		charged,
	}))
}

/// How often each keyword is searched a month in the country `at` is in; one task, charged unless held.
///
/// 400 no keyword, or more than 1000, or a language not a two-letter code; 503 no DataForSEO account.
async fn keyword_volumes(Spends(caller, _): Spends<DataForSeoTask, Caller>, State(s): State<ApiState>, Body(b): Body<KeywordsIn>) -> ApiResult<Json<VolumesDto>> {
	if b.keywords.is_empty() || b.keywords.len() > MAX_TERMS {
		return Err(Refusal::new(Code::BadRequest, format!("{} keywords: a volume is asked of 1 to {MAX_TERMS}", b.keywords.len())));
	}
	let body = task(&b)?;
	let (answer, charged) = buy(&s, caller.user_id, DataForSeoTask::SearchVolume, VOLUMES, &body, "Keyword volumes").await?;
	Ok(Json(VolumesDto { volumes: items(&answer), charged }))
}

/// The one task asking `b`'s keywords, sorted and each once, so asking them again is the same task.
fn task(b: &KeywordsIn) -> ApiResult<String> {
	if b.language.len() != 2 || !b.language.bytes().all(|c| c.is_ascii_lowercase()) {
		return Err(Refusal::new(Code::BadRequest, format!("{:?} is not a language's two-letter code", b.language)));
	}
	let mut sorted: Vec<String> = b.keywords.iter().map(|k| k.trim().to_lowercase()).collect();
	sorted.sort();
	sorted.dedup();
	Ok(serde_json::json!([{ "keywords": sorted, "location_coordinate": format!("{},{}", b.at.lat, b.at.lng), "language_code": b.language }]).to_string())
}

/// `body` at `url` bought of DataForSEO for `owner`, or held already; with what was charged.
async fn buy(s: &ApiState, owner: uuid::Uuid, task: DataForSeoTask, url: &str, body: &str, label: &str) -> ApiResult<(serde_json::Value, Option<i64>)> {
	let p = connected(s)?;
	let dfs = p.maps_pack.as_ref().as_ref().map_err(|why| Refusal::new(Code::Unavailable, why.clone()))?;
	s.sign_in.panel.dataforseo(dfs, owner, task, url, body, None, label).await.map_err(|e| match e {
		sa_panel::serp::SerpError::Unpaid(why) => Refusal::new(Code::Unaffordable, why),
		sa_panel::serp::SerpError::Refused(why) => Refusal::new(Code::Conflict, format!("DataForSEO refused it: {why}")),
		sa_panel::serp::SerpError::Failed(e) => Refusal::new(Code::BadGateway, format!("{e:#}")),
	})
}

/// Each keyword an answer gives, with its volume and competition.
fn items(answer: &serde_json::Value) -> Vec<VolumeDto> {
	answer["tasks"][0]["result"]
		.as_array()
		.map_or(&[][..], Vec::as_slice)
		.iter()
		.filter_map(|i| {
			Some(VolumeDto {
				keyword: i["keyword"].as_str()?.to_owned(),
				volume: i["search_volume"].as_u64(),
				competition: i["competition_index"].as_u64().and_then(|c| u8::try_from(c).ok()),
			})
		})
		.collect()
}
