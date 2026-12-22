//! A GBP's reviews against the rivals it ranks with (docs/ARCHITECTURE.md, Rank scans): the 3 ranked above it at the
//! most cells of its latest ended scan, each as the answers held read it over time, and the GBP as the review archive
//! holds it. Buys nothing.
//!
//! ```text
//! GET /gmbs/{id}/scorecard ── the latest ended scan ─▶ Read::above, top 3 ─▶ Panel::readings, the last 90 days
//!                          ─▶ reviews, rating (as the scan read them), pace (Google's count's change)
//!                          ─▶ the GBP's newest review and replies, of the archive as the caller
//! ```

use axum::{Extension, Json, extract::State, http::Method};
use ev_lib::api::{Ids, JsonSchema};
use gmaps_scan_core::scan::{Above, Read};
use jiff::{SignedDuration, Timestamp};
use sa_panel::{
	Refused,
	scans::{Reading, Scan, State as ScanState},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
	api::{ApiResult, Id},
	http::{ApiRoute, ApiState, SLOW},
	model::data,
	review_replies::{Board, archived},
	scans,
	signin::Caller,
};

/// The rivals a GBP is held against.
const RIVALS: usize = 3;
/// Judgment: how far back a pace is read.
const WINDOW: SignedDuration = SignedDuration::from_hours(90 * 24);
/// Judgment: the least span a pace is read over.
const MIN_SPAN: SignedDuration = SignedDuration::from_hours(14 * 24);
const MONTH_DAYS: f64 = 30.;

/// A GBP's rivals: a scan of it read, and those it ranks above the GBP at the most cells of every term, most first.
pub(crate) struct Rivals {
	pub(crate) read: Read,
	pub(crate) above: Vec<Above>,
}

impl Rivals {
	pub(crate) fn of(read: Read) -> Self {
		let ours = read.setup.target.as_ref().expect("a GBP's scan follows it");
		let above = read.above(&ours.place_id, &(0..read.setup.terms.len()).collect::<Vec<_>>()).into_iter().take(RIVALS).collect();
		Self { read, above }
	}
}

/// The owner's GBP's rivals, off its latest ended scan of Maps; none before one ended.
pub(crate) async fn rivals(s: &ApiState, owner: Uuid, gmb: i64) -> ApiResult<Option<(Scan, Rivals)>> {
	let panel = &s.sign_in.panel;
	let ended = panel
		.scans_of(owner, gmb)
		.await??
		.into_iter()
		.filter(|s| matches!(s.state, ScanState::Done | ScanState::Partial) && !matches!(s.setup.source, gmaps_scan_core::scan::Source::Answers { .. })) // an answers scan reads who is named, not where places rank
		.max_by_key(|s| s.ended_at);
	let Some(scan) = ended else { return Ok(None) };
	let (scan, cells) = panel.scan(owner, scan.id).await??;
	let (read, _) = scans::read(s, &scan, cells).await?;
	Ok(Some((scan, Rivals::of(read))))
}

/// `GET /gmbs/{id}/scorecard`.
#[derive(Debug, JsonSchema, Serialize)]
#[schemars(rename = "ReviewScorecard")]
pub(crate) struct Scorecard {
	/// The scan its rivals are of; none until one of the GBP ended.
	scan: Option<ScanRef>,
	/// The GBP first, then its rivals, the most above it first.
	rows: Vec<Row>,
}

#[derive(Debug, JsonSchema, Serialize)]
#[schemars(rename = "ReviewScorecardScan")]
struct ScanRef {
	id: i64,
	/// RFC 3339.
	ended_at: String,
	terms: Vec<String>,
}

/// One place's reviews.
#[derive(Debug, JsonSchema, Serialize)]
#[schemars(rename = "ReviewScorecardRow")]
pub(crate) struct Row {
	place_id: String,
	/// None: nothing held describes it.
	name: Option<String>,
	/// A rival's: the cells it ranks above the GBP at, of those answered.
	above: Option<Share>,
	/// Google's count and star average, as the scan read them, else as last read; none, nothing held describes it.
	reviews: Option<u32>,
	rating: Option<f64>,
	pace: Pace,
	/// Each read of its count, oldest first, over the window a pace is read in.
	readings: Vec<ReadingDto>,
	/// The GBP's alone; a rival's reviews are read only as Google's count and rating.
	archive: Option<Archive>,
}

#[derive(Debug, JsonSchema, Serialize)]
#[schemars(rename = "ReviewScorecardShare")]
struct Share {
	cells: usize,
	of: usize,
}

#[derive(Debug, JsonSchema, Serialize)]
#[schemars(rename = "ReviewScorecardReading")]
struct ReadingDto {
	/// RFC 3339.
	at: String,
	rating: Option<f64>,
	reviews: u32,
}

/// How fast Google's count of its reviews moves: new less removed, a month.
#[derive(Debug, JsonSchema, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
#[schemars(rename = "ReviewScorecardPace")]
enum Pace {
	Held {
		per_month: f64,
		days: f64,
	},
	/// Read at one moment of the window.
	ReadOnce,
	/// Read over less than the least span.
	Short {
		days: f64,
	},
	/// Not read in the window.
	Unread,
}

/// What the review archive holds of the GBP.
#[derive(Debug, JsonSchema, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
#[schemars(rename = "ReviewScorecardArchive")]
enum Archive {
	Read {
		/// Its newest live review's date, as estimated when first seen; none, no live review dated.
		newest: Option<String>,
		/// Live reviews the owner replied to.
		replied: usize,
		live: usize,
	},
	/// The archive tracks no place of it.
	Untracked,
	/// It did not answer.
	Failed { detail: String },
}

/// A member's GMB as the archive's overview names it, what the scorecard reads of it.
#[derive(Deserialize)]
struct Overview {
	gmbs: Vec<Tracked>,
}

#[derive(Deserialize)]
struct Tracked {
	id: i64,
	track: Track,
}

#[derive(Deserialize)]
struct Track {
	target: Target,
}

#[derive(Deserialize)]
struct Target {
	id: i64,
}

pub(crate) fn routes() -> Vec<ApiRoute> {
	vec![ApiRoute::new(Method::GET, "/gmbs/{id}/scorecard", SLOW, review_scorecard)]
}

/// The caller's GBP's reviews against the 3 rivals ranked above it at the most cells of its latest ended scan: Google's
/// count, rating and its pace off the answers held, and its own newest review and replies off the review archive.
/// Buys nothing.
///
/// 404 no such GBP; 409 a draft, which has no place; 503 placement is not connected.
async fn review_scorecard(State(s): State<ApiState>, Extension(caller): Extension<Caller>, Ids(Id { id }): Ids<Id<i64>>) -> ApiResult<Json<Scorecard>> {
	let rivals = rivals(&s, caller.user_id, id).await?;
	let rows = rows(&s, &caller, id, rivals.as_ref().map(|(_, r)| r)).await?;
	let scan = rivals.map(|(scan, r)| ScanRef {
		id: scan.id,
		ended_at: scan.ended_at.expect("ended").to_string(),
		terms: r.read.setup.terms,
	});
	Ok(Json(Scorecard { scan, rows }))
}

/// The owner's GBP `gmb` and its `rivals`.
pub(crate) async fn rows(s: &ApiState, caller: &Caller, gmb: i64, rivals: Option<&Rivals>) -> ApiResult<Vec<Row>> {
	let read = rivals.map(|r| &r.read);
	let above = rivals.map_or(&[][..], |r| &r.above);
	let ids: Vec<String> = above.iter().map(|a| a.id.clone()).collect();
	let now = Timestamp::now();
	let (g, mut readings) = s.sign_in.panel.readings(caller.user_id, gmb, &ids, now - WINDOW).await??;
	let ours = g.place_id.clone().ok_or_else(|| Refused::Conflict("a draft has no place on Google".to_owned()))?;
	let answered = read.map_or(0, |r| r.figures(&ours, &(0..r.setup.terms.len()).collect::<Vec<_>>(), &r.asked()).answered);
	let described = read.map(Read::by_id).unwrap_or_default();
	let mut row = |id: String, name: Option<String>, above: Option<Share>, archive: Option<Archive>| {
		let held = readings.remove(&id).unwrap_or_default(); // a place no answer read in the window
		let (reviews, rating) = match (described.get(id.as_str()), held.last()) {
			(Some(p), _) => (Some(p.reviews), p.rating),
			(None, Some(r)) => (Some(r.reviews), r.rating),
			(None, None) => (None, None),
		};
		Row {
			name: name.or_else(|| described.get(id.as_str()).map(|p| p.name.clone())),
			place_id: id,
			above,
			reviews,
			rating,
			pace: pace(&held),
			readings: held
				.iter()
				.map(|r| ReadingDto {
					at: r.at.to_string(),
					rating: r.rating,
					reviews: r.reviews,
				})
				.collect(),
			archive,
		}
	};
	let mut out = vec![row(ours, Some(g.name.clone()), None, Some(archive(s, caller, gmb).await))];
	for a in above {
		out.push(row(a.id.clone(), None, Some(Share { cells: a.cells, of: answered }), None));
	}
	Ok(out)
}

/// Google's count's change over `held`, a month's worth.
fn pace(held: &[Reading]) -> Pace {
	let (Some(first), Some(last)) = (held.first(), held.last()) else { return Pace::Unread };
	let span = last.at.duration_since(first.at);
	let days = span.as_secs_f64() / 86_400.;
	match span {
		_ if span.is_zero() => Pace::ReadOnce,
		_ if span < MIN_SPAN => Pace::Short { days },
		_ => Pace::Held {
			per_month: (f64::from(last.reviews) - f64::from(first.reviews)) * MONTH_DAYS / days,
			days,
		},
	}
}

/// What the archive holds of the GBP, asked as `caller`.
async fn archive(s: &ApiState, caller: &Caller, gmb: i64) -> Archive {
	let read = async {
		let overview: Vec<Overview> = archived(s, caller.clone(), "/me/overview").await?.ok_or("its overview answered 404")?;
		let Some(target) = overview.into_iter().flat_map(|o| o.gmbs).find(|t| t.id == gmb).map(|t| t.track.target.id) else {
			return Ok(Archive::Untracked);
		};
		let Some(board) = archived::<Board>(s, caller.clone(), &format!("/me/gmbs/{gmb}/tracks/{target}/board")).await? else {
			return Ok(Archive::Untracked);
		};
		let live = &board.snapshotted;
		Ok(Archive::Read {
			newest: live.iter().filter_map(|c| c.review.published_est).max().map(|t| t.to_string()),
			replied: live.iter().filter(|c| c.review.reply.is_some()).count(),
			live: live.len(),
		})
	};
	read.await.unwrap_or_else(|detail: String| Archive::Failed { detail })
}

/// `rows` as the model is told them.
pub(crate) fn evidence(rows: &[Row]) -> String {
	let lines: Vec<String> = rows
		.iter()
		.map(|r| {
			let who = match (&r.archive, &r.name) {
				(Some(_), _) => "ours".to_owned(),
				(None, Some(n)) => data(n),
				(None, None) => format!("{} (its details are not held)", data(&r.place_id)),
			};
			let count = match (r.reviews, r.rating) {
				(Some(n), Some(stars)) => format!("{n} reviews rated {stars:.1}"),
				(Some(n), None) => format!("{n} reviews, no rating"),
				(None, _) => "its reviews: not held".to_owned(),
			};
			let pace = match r.pace {
				Pace::Held { per_month, days } => format!("Google's count moved {per_month:+.1} a month over {days:.0} days"),
				Pace::ReadOnce => "its pace: not held (read once)".to_owned(),
				Pace::Short { days } => format!("its pace: not held (read over {days:.0} days only)"),
				Pace::Unread => "its pace: not held (not read in 90 days)".to_owned(),
			};
			let archive = match &r.archive {
				None => "its newest review and replies: not held (a rival is read only as Google's count)".to_owned(),
				Some(Archive::Read { newest, replied, live }) => format!(
					"newest review {}; replied to {replied} of {live} live reviews",
					newest.as_deref().map_or("not dated".to_owned(), |n| format!("posted about {n}"))
				),
				Some(Archive::Untracked) => "its newest review and replies: not held (the review archive does not track it)".to_owned(),
				Some(Archive::Failed { detail }) => format!("its newest review and replies: not held (the review archive did not answer: {})", data(detail)),
			};
			let above = r.above.as_ref().map_or(String::new(), |a| format!("; above ours at {} of {} cells", a.cells, a.of));
			format!("- {who}: {count}; {pace}; {archive}{above}")
		})
		.collect();
	format!("<reviews>\n{}\n</reviews>", lines.join("\n"))
}
