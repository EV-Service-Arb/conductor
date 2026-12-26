//! Rank scans (`sa_panel::scans`) under `/api/v1`, and the worker `serve` runs them with.
//!
//! ```text
//! POST /scans/quote ────────── what a setup of a Via asks, at the caller's prices, against their balance
//! POST /gmbs/{id}/scans ─────── queued ─▶ run: asks since it began ─▶ each bought of its Via ─▶ its cells kept as answered
//! GET  /scans/{id} ──────────── its read: the setup, every cell kept, the places they name (their details held)
//! POST /scans/{id}/stop|resume  GET /scans: those under way, the hotbar's
//! ```

use std::collections::HashSet;

use axum::{Extension, Json, extract::State, http::Method, response::NoContent};
use ev_lib::api::{Body, Created, Ids, JsonSchema, Refusal};
use futures::{StreamExt, stream::FuturesUnordered};
use gmaps_scan::scan as scanned;
use gmaps_scan_core::{
	Ask, Searches, Via,
	scan::{Figures, Read, Setup, Source},
};
use jiff::Timestamp;
use sa_panel::{
	Panel,
	bought::BuyError,
	scans::{Batch, BatchKind, Cell, Cut, Scan, State as ScanState},
};
use sa_wire::prices::{ListingAsk, MapsAsk, Payer, PlaceAsk, Spends};
use serde::{Deserialize, Serialize};

use crate::{
	api::{ApiResult, Code, Id},
	http::{ApiRoute, ApiState, SLOW, USER},
	placement::{Placement, blocking, connected},
	signin::Caller,
};

/// Scans run at once: each its requests one at a time.
const AT_ONCE: usize = 4;

/// The longest the worker waits before it looks at the schedules again.
const SCHEDULES_AT_MOST: std::time::Duration = std::time::Duration::from_secs(3600);

/// Runs every scan queued, a few at once, until `shutdown`; one running when it comes resumes at the next start.
pub async fn run(panel: Panel, placement: Placement, mut shutdown: tokio::sync::watch::Receiver<bool>) {
	let mut running = FuturesUnordered::new();
	let mut ids: HashSet<i64> = HashSet::new();
	//LOOP: runs until shutdown
	loop {
		let next = match panel.run_schedules(Timestamp::now()).await {
			Ok(next) => next,
			Err(e) => {
				tracing::error!(error = format!("{e:#}"), "running the rank scan schedules due");
				None
			}
		};
		// a schedule made since is told by `scan_queued`; an hour bounds a clock that jumped
		let wait = next.map_or(SCHEDULES_AT_MOST, |at| at.duration_since(Timestamp::now()).unsigned_abs().min(SCHEDULES_AT_MOST));
		match panel.scans_due().await {
			Ok(due) =>
				for scan in due {
					if running.len() >= AT_ONCE {
						break;
					}
					if !ids.insert(scan.id) {
						continue;
					}
					running.push(run_one(panel.clone(), placement.clone(), scan));
				},
			Err(e) => tracing::error!(error = format!("{e:#}"), "listing the rank scans due"),
		}
		tokio::select! {
			Some(id) = running.next(), if !running.is_empty() => {
				ids.remove(&id);
			}
			() = panel.scan_queued() => {}
			() = tokio::time::sleep(wait) => {}
			_ = shutdown.changed() => return,
		}
	}
}

#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "RankScan")]
pub(crate) struct ScanDto {
	id: i64,
	/// None: a scan of an area, which follows no GBP.
	gmb_id: Option<i64>,
	setup: Setup,
	/// What makes two scans comparable point by point.
	setup_id: String,
	/// Who answers its listings and places; none for a Maps pack's.
	via: Option<Via>,
	state: ScanState,
	/// RFC 3339: what it reads is answered since.
	started_at: String,
	ended_at: Option<String>,
	/// Why it ended short of done.
	why: Option<String>,
	/// Listings and places bought, each charged at the buy.
	searches: i64,
	rivals: i64,
	/// Tokens charged for those.
	spent: i64,
	/// Cells kept, answered or refused, of every point asked for every term.
	cells: usize,
	of: usize,
	/// Its target's over every term and point answered so far; none for a scan of rivals alone.
	figures: Option<Figures>,
	/// Its target's per term, by [`Setup::terms`]' index; empty for a scan of rivals alone.
	by_term: Vec<Figures>,
	/// The schedule it is a run of.
	schedule: Option<i64>,
	/// How much worse its ATRP read than its schedule's run before, past the schedule's threshold.
	dropped: Option<f64>,
	batch: Option<i64>,
}
impl ScanDto {
	/// `s` with its figures over `kept`.
	fn of(s: Scan, kept: Vec<Cell>) -> Self {
		let mut cells = vec![vec![None; s.setup.n()]; s.setup.terms.len()];
		for c in kept {
			if let Ok(a) = c.answer {
				cells[c.term][c.point] = Some(a);
			}
		}
		let read = Read {
			setup: s.setup.clone(),
			cells,
			places: Vec::new(),
		};
		Self {
			figures: headline(&read),
			by_term: by_term(&read),
			..Self::from(s)
		}
	}
}
impl From<Scan> for ScanDto {
	fn from(s: Scan) -> Self {
		Self {
			figures: None,
			by_term: Vec::new(),
			of: s.setup.on().count() * s.setup.terms.len(),
			setup_id: s.setup.id(),
			via: s.via,
			id: s.id,
			gmb_id: s.gmb_id,
			state: s.state,
			started_at: s.started_at.to_string(),
			ended_at: s.ended_at.map(|t| t.to_string()),
			why: s.why,
			searches: s.searches,
			rivals: s.rivals,
			spent: s.spent,
			cells: s.cells,
			schedule: s.schedule,
			dropped: s.dropped,
			batch: s.batch,
			setup: s.setup,
		}
	}
}

#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "RankScans")]
pub(crate) struct ScansDto {
	scans: Vec<ScanDto>,
}

/// A scan under way, by its GBP's name.
#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "RankScanUnderWay")]
pub(crate) struct UnderWayDto {
	scan: ScanDto,
	gmb: String,
	/// What its orderings cost at most at today's prices, in millionths of a dollar: what it was quoted, rivals aside.
	quoted: i64,
	/// Its batch's title, when it is one of many.
	batch: Option<String>,
}

#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "RankScansUnderWay")]
pub(crate) struct UnderWaysDto {
	scans: Vec<UnderWayDto>,
}

/// A scan as read: what each point answered, and why Google refused those it did.
#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "RankScanRead")]
pub(crate) struct ReadDto {
	scan: ScanDto,
	read: Read,
	refused: Vec<RefusedDto>,
}

#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "RankScanRefused")]
pub(crate) struct RefusedDto {
	term: usize,
	point: usize,
	why: String,
}

/// A setup, and who answers its listings: one of `GET /scans/sources`' vias; none for a Maps pack's.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RankScanIn")]
pub(crate) struct ScanIn {
	setup: Setup,
	via: Option<Via>,
}

/// What a setup asks, at the caller's prices on our accounts: their own Maps keys cost nothing.
#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "RankScanQuote")]
pub(crate) struct QuoteDto {
	/// Orderings: listings, or Maps packs.
	searches: Searches,
	/// Tokens an ordering at most, in the units its Via reads it in.
	search: i64,
	/// A rival's description, bought once whatever scan names it first; none for the Maps pack, which
	/// describes them.
	rival: Option<i64>,
	balance: i64,
}

/// A setup scanned again every few days, as its person set it.
#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "RankScanSchedule")]
pub(crate) struct ScheduleDto {
	id: i64,
	gmb_id: i64,
	setup: Setup,
	setup_id: String,
	via: Option<Via>,
	every_days: u8,
	alerts: Alerts,
	/// RFC 3339.
	created_at: String,
	next_at: String,
	stopped_at: Option<String>,
	why: Option<String>,
	/// What a run's orderings cost at most at today's prices, in millionths of a dollar, rivals aside.
	run: i64,
}

/// Whether a schedule's runs raise rank_drop: its person says, there is no default.
#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(rename = "RankScanAlerts")]
pub(crate) enum Alerts {
	Off,
	/// When a run's ATRP is this many places worse than the run before.
	DropBy {
		places: f64,
	},
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RankScanScheduleIn")]
pub(crate) struct ScheduleIn {
	setup: Setup,
	via: Option<Via>,
	every_days: u8,
	alerts: Alerts,
}

#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "RankScanSchedules")]
pub(crate) struct SchedulesDto {
	schedules: Vec<ScheduleDto>,
}

/// Each of the caller's GBPs whose latest scheduled run dropped, with that run.
#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "RankDrops")]
pub(crate) struct DropsDto {
	drops: Vec<ScanDto>,
}

/// Scans of many at once, each with its figures.
#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "RankScanBatch")]
pub(crate) struct BatchDto {
	id: i64,
	kind: BatchKind,
	title: String,
	/// A category's: its trade (gcid) and country.
	trade: Option<String>,
	country: Option<String>,
	/// RFC 3339.
	created_at: String,
	cut: Vec<Cut>,
	scans: Vec<ScanDto>,
}

#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "RankScanBatches")]
pub(crate) struct BatchesDto {
	/// Newest first, each without its scans.
	batches: Vec<BatchDto>,
}

/// One scan of a batch: of a GBP of the caller's, or (an area's batch) of none.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RankScanBatchScan")]
pub(crate) struct BatchScanIn {
	gmb: Option<i64>,
	setup: Setup,
}

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RankScanBatchIn")]
pub(crate) struct BatchIn {
	kind: BatchKind,
	title: String,
	trade: Option<String>,
	country: Option<String>,
	/// Who answers every scan's listings; none for Maps pack scans.
	via: Option<Via>,
	/// In the order the launcher put them.
	scans: Vec<BatchScanIn>,
	/// What the launcher left out, and why.
	cut: Vec<Cut>,
}

/// Who may answer a listing's scan on this conductor, and why the Maps pack or AI answers cannot be scanned,
/// when they cannot.
#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "RankScanSources")]
pub(crate) struct SourcesDto {
	vias: Vec<Via>,
	maps_pack: Option<String>,
	answers: Option<String>,
}

pub(crate) fn routes() -> Vec<ApiRoute> {
	use Method as M;
	vec![
		ApiRoute::new(M::GET, "/gmbs/{id}/scans", USER, rank_scans),
		ApiRoute::new(M::POST, "/gmbs/{id}/scans", USER, start_rank_scan),
		ApiRoute::new(M::POST, "/scans/quote", USER, quote_rank_scan),
		ApiRoute::new(M::GET, "/scans/sources", USER, rank_scan_sources),
		ApiRoute::new(M::GET, "/scans/drops", USER, rank_drops),
		ApiRoute::new(M::GET, "/scans/batches", USER, rank_scan_batches),
		ApiRoute::new(M::POST, "/scans/batches", USER, start_rank_scan_batch),
		ApiRoute::new(M::GET, "/scans/batches/{id}", USER, rank_scan_batch),
		ApiRoute::new(M::GET, "/gmbs/{id}/schedules", USER, rank_scan_schedules),
		ApiRoute::new(M::POST, "/gmbs/{id}/schedules", USER, schedule_rank_scan),
		ApiRoute::new(M::POST, "/schedules/{id}/stop", USER, stop_rank_scan_schedule),
		ApiRoute::new(M::GET, "/scans", USER, rank_scans_under_way),
		ApiRoute::new(M::GET, "/scans/{id}", SLOW, rank_scan),
		ApiRoute::new(M::POST, "/scans/{id}/stop", USER, stop_rank_scan),
		ApiRoute::new(M::POST, "/scans/{id}/resume", USER, resume_rank_scan),
	]
}

/// The caller's GBP's rank scans, newest first.
async fn rank_scans(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Ids(Id { id }): Ids<Id<i64>>) -> ApiResult<Json<ScansDto>> {
	let scans = panel.scans_of(caller.user_id, id).await??;
	let mut out = Vec::with_capacity(scans.len());
	for s in scans {
		let (s, kept) = panel.scan(caller.user_id, s.id).await??;
		out.push(ScanDto::of(s, kept));
	}
	Ok(Json(ScansDto { scans: out }))
}

/// Queues a rank scan of the caller's GBP, its setup following the GBP's place, its listings of the Via
/// named; run at once, each bought on the caller's keys, else charged at the buy.
///
/// 400 a setup no scan could be asked with, one following another place, or a listing's naming no Via;
/// 404 no such GBP; 409 a GBP not on Google yet (Draft, Verifying); 503 a source or Via not configured here.
async fn start_rank_scan(
	Spends(caller, _): Spends<((ListingAsk, PlaceAsk), MapsAsk), Caller>,
	State(s): State<ApiState>,
	Ids(Id { id }): Ids<Id<i64>>,
	Body(ScanIn { setup, via }): Body<ScanIn>,
) -> ApiResult<Created<ScanDto>> {
	if let Some(why) = unavailable(&s, &setup.source, via) {
		return Err(Refusal::new(Code::Unavailable, why));
	}
	let scan = s.sign_in.panel.start_scan(caller.payer(), id, setup, via, Timestamp::now()).await??;
	tracing::info!(user_id = %caller.user_id, gmb = id, scan = scan.id, "rank scan queued");
	Ok(Created(scan.into()))
}

/// What a setup of a Via asks, and at what the caller pays; buys nothing.
///
/// 400 a setup no scan could be asked with, or a depth its Via cannot read.
async fn quote_rank_scan(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Body(ScanIn { setup, via }): Body<ScanIn>) -> ApiResult<Json<QuoteDto>> {
	setup.check().map_err(|e| Refusal::new(Code::BadRequest, e.to_string()))?;
	let p = panel.scan_prices(caller.payer()).await?;
	let (search, rival) = p.of(&setup, via).map_err(|why| Refusal::new(Code::BadRequest, why))?;
	Ok(Json(QuoteDto {
		searches: setup.searches(),
		search,
		rival,
		balance: p.balance,
	}))
}

/// The caller's GBP's schedules, newest first, stopped ones too, each with what a run costs today.
async fn rank_scan_schedules(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Ids(Id { id }): Ids<Id<i64>>) -> ApiResult<Json<SchedulesDto>> {
	let all = panel.schedules_of(caller.user_id, id).await??;
	let p = panel.scan_prices(caller.payer()).await?;
	Ok(Json(SchedulesDto {
		schedules: all.into_iter().map(|s| schedule_dto(s, &p)).collect::<ApiResult<_>>()?,
	}))
}

/// Scans a setup of the caller's GBP every few days, its first run now, until stopped; each run charged
/// as a scan is. Its alerts are said: off, or a drop in places.
///
/// As a scan is refused, and: 400 a cadence not 1, 7, 14 or 30 days, or a drop not a positive number;
/// 503 a source this conductor cannot scan.
async fn schedule_rank_scan(
	Spends(caller, _): Spends<((ListingAsk, PlaceAsk), MapsAsk), Caller>,
	State(s): State<ApiState>,
	Ids(Id { id }): Ids<Id<i64>>,
	Body(b): Body<ScheduleIn>,
) -> ApiResult<Created<ScheduleDto>> {
	if let Some(why) = unavailable(&s, &b.setup.source, b.via) {
		return Err(Refusal::new(Code::Unavailable, why));
	}
	let drop_by = match b.alerts {
		Alerts::Off => None,
		Alerts::DropBy { places } => Some(places),
	};
	let panel = &s.sign_in.panel;
	let schedule = panel.schedule_scan(caller.user_id, id, b.setup, b.via, b.every_days, drop_by, Timestamp::now()).await??;
	tracing::info!(user_id = %caller.user_id, gmb = id, schedule = schedule.id, "rank scan scheduled");
	let p = panel.scan_prices(caller.payer()).await?;
	Ok(Created(schedule_dto(schedule, &p)?))
}

/// Stops the caller's schedule: no run more; one under way runs on.
async fn stop_rank_scan_schedule(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Ids(Id { id }): Ids<Id<i64>>) -> ApiResult<NoContent> {
	panel.stop_schedule(caller.user_id, id, Timestamp::now()).await??;
	Ok(NoContent)
}

/// Queues scans of many at once, as one batch: the caller's GBPs (their pins, or a category's), each
/// on its own setup, or one grid over an area with no GBP of theirs. All or none.
///
/// As a scan is refused, and: 400 a batch with no scan, an area's with more than one or one following a
/// GBP, a category's without its trade and country; 409 first searches costing more than the caller
/// holds; 503 a source this conductor cannot scan.
async fn start_rank_scan_batch(Spends(caller, _): Spends<((ListingAsk, PlaceAsk), MapsAsk), Caller>, State(s): State<ApiState>, Body(b): Body<BatchIn>) -> ApiResult<Created<BatchDto>> {
	if let Some(why) = b.scans.iter().find_map(|x| unavailable(&s, &x.setup.source, b.via)) {
		return Err(Refusal::new(Code::Unavailable, why));
	}
	let category = match (b.trade, b.country) {
		(Some(t), Some(c)) => Some((t, c)),
		(None, None) => None,
		_ => return Err(Refusal::new(Code::BadRequest, "a category is its trade and its country, both".to_owned())),
	};
	let scans = b.scans.into_iter().map(|x| (x.gmb, x.setup)).collect();
	let (batch, scans) = s
		.sign_in
		.panel
		.start_batch(caller.payer(), b.kind, b.title, category, scans, b.via, b.cut, Timestamp::now())
		.await??;
	tracing::info!(user_id = %caller.user_id, batch = batch.id, scans = scans.len(), "rank scan batch queued");
	Ok(Created(batch_dto(batch, scans.into_iter().map(ScanDto::from).collect())))
}

/// The caller's batches, newest first, without their scans.
async fn rank_scan_batches(State(panel): State<Panel>, Extension(caller): Extension<Caller>) -> ApiResult<Json<BatchesDto>> {
	Ok(Json(BatchesDto {
		batches: panel.batches(caller.user_id).await?.into_iter().map(|b| batch_dto(b, Vec::new())).collect(),
	}))
}

/// The caller's batch, each scan with its target's figures, whole and per term.
async fn rank_scan_batch(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Ids(Id { id }): Ids<Id<i64>>) -> ApiResult<Json<BatchDto>> {
	let (batch, scans) = panel.batch(caller.user_id, id).await??;
	let mut out = Vec::with_capacity(scans.len());
	for s in scans {
		let (s, kept) = panel.scan(caller.user_id, s.id).await??;
		out.push(ScanDto::of(s, kept));
	}
	Ok(Json(batch_dto(batch, out)))
}

fn batch_dto(b: Batch, scans: Vec<ScanDto>) -> BatchDto {
	let (trade, country) = b.category.unzip();
	BatchDto {
		id: b.id,
		kind: b.kind,
		title: b.title,
		trade,
		country,
		created_at: b.created_at.to_string(),
		cut: b.cut,
		scans,
	}
}

/// The caller's GBPs whose latest scheduled run dropped past its schedule's threshold: their Rank ↓.
async fn rank_drops(State(panel): State<Panel>, Extension(caller): Extension<Caller>) -> ApiResult<Json<DropsDto>> {
	Ok(Json(DropsDto {
		drops: panel.rank_drops(caller.user_id).await?.into_iter().map(ScanDto::from).collect(),
	}))
}

fn schedule_dto(s: sa_panel::scans::Schedule, p: &sa_panel::scans::Prices) -> ApiResult<ScheduleDto> {
	let (price, _) = p.of(&s.setup, s.via).map_err(|why| eyre::eyre!("schedule {}: {why}", s.id))?;
	let searches = s.setup.searches();
	Ok(ScheduleDto {
		id: s.id,
		gmb_id: s.gmb_id,
		setup_id: s.setup.id(),
		via: s.via,
		every_days: s.every_days,
		alerts: s.drop_by.map_or(Alerts::Off, |places| Alerts::DropBy { places }),
		created_at: s.created_at.to_string(),
		next_at: s.next_at.to_string(),
		stopped_at: s.stopped.as_ref().map(|(at, _)| at.to_string()),
		why: s.stopped.map(|(_, why)| why),
		run: price * i64::try_from(searches.first).expect("a scan asks under 2^63 searches"),
		setup: s.setup,
	})
}

/// Who may answer a listing's scan here, and why the Maps pack or AI answers cannot be scanned, when they cannot:
/// the launcher shows it beside the source.
async fn rank_scan_sources(State(s): State<ApiState>) -> ApiResult<Json<SourcesDto>> {
	Ok(Json(SourcesDto {
		vias: s.placement.as_ref().map_or_else(Vec::new, |p| p.listings.vias()),
		maps_pack: unavailable(
			&s,
			&Source::MapsPack {
				zoom: 15,
				device: gmaps_scan_core::scan::Device::Mobile,
			},
			None,
		),
		answers: unavailable(
			&s,
			&Source::Answers {
				engine: gmaps_scan_core::ai::Engine::AiMode,
				rivals: Vec::new(),
			},
			None,
		),
	}))
}

/// Why `source` of `via` cannot be scanned here, when it cannot.
fn unavailable(s: &ApiState, source: &Source, via: Option<Via>) -> Option<String> {
	let Some(p) = &s.placement else {
		return Some("placement is not connected: scans read through its work dir".to_owned());
	};
	match (source, via) {
		(Source::Listing, Some(via)) => (!p.listings.vias().contains(&via)).then(|| format!("{via} is not configured on this server")),
		(Source::MapsPack { .. }, _) => p.packs.is_none().then(|| "no Maps pack source is configured on this server".to_owned()),
		(Source::Answers { .. }, _) => p.answers.is_none().then(|| "no AI answers source is configured on this server".to_owned()),
		(Source::Listing, None) => None, // refused at the start: a listing's scan names its Via
	}
}

/// The caller's rank scans queued or running.
async fn rank_scans_under_way(State(panel): State<Panel>, Extension(caller): Extension<Caller>) -> ApiResult<Json<UnderWaysDto>> {
	let scans = panel.scans_under_way(caller.user_id).await?;
	let p = panel.scan_prices(caller.payer()).await?;
	let mut titles: std::collections::HashMap<i64, String> = std::collections::HashMap::new();
	for b in scans.iter().filter_map(|(s, _)| s.batch) {
		if let std::collections::hash_map::Entry::Vacant(e) = titles.entry(b) {
			e.insert(panel.batch(caller.user_id, b).await??.0.title);
		}
	}
	Ok(Json(UnderWaysDto {
		scans: scans
			.into_iter()
			.map(|(scan, gmb)| {
				let (price, _) = p.of(&scan.setup, scan.via).map_err(|why| eyre::eyre!("rank scan {}: {why}", scan.id))?;
				let quoted = price * i64::try_from(scan.setup.searches().first).expect("a scan asks under 2^63 searches");
				let batch = scan.batch.map(|b| titles[&b].clone());
				Ok(UnderWayDto {
					scan: scan.into(),
					gmb,
					quoted,
					batch,
				})
			})
			.collect::<ApiResult<_>>()?,
	}))
}

/// The caller's rank scan as read so far: every cell kept, the places they name whose details are held.
///
/// 503 while placement is not connected: a place's details are read through its work dir.
async fn rank_scan(State(s): State<ApiState>, Extension(caller): Extension<Caller>, Ids(Id { id }): Ids<Id<i64>>) -> ApiResult<Json<ReadDto>> {
	let (scan, kept) = s.sign_in.panel.scan(caller.user_id, id).await??;
	let (read, refused) = read(&s, &scan, kept).await?;
	Ok(Json(ReadDto {
		scan: ScanDto {
			figures: headline(&read),
			by_term: by_term(&read),
			..scan.into()
		},
		read,
		refused,
	}))
}

/// `scan` as read over its cells `kept`, with the places they name whose details are held; and the cells refused.
pub(crate) async fn read(s: &ApiState, scan: &Scan, kept: Vec<Cell>) -> ApiResult<(Read, Vec<RefusedDto>)> {
	let p = connected(s)?.clone();
	let mut cells = vec![vec![None; scan.setup.n()]; scan.setup.terms.len()];
	let mut refused = Vec::new();
	for Cell { term, point, answer } in kept {
		match answer {
			Ok(a) => cells[term][point] = Some(a),
			Err(why) => refused.push(RefusedDto { term, point, why }),
		}
	}
	let setup = scan.setup.clone();
	let places = blocking(&s.sign_in.panel, &p, Some(scan.started_at), move |work| Ok(scanned::read(&setup, work)?.places)).await?;
	let read = Read {
		setup: scan.setup.clone(),
		cells,
		places,
	};
	Ok((read, refused))
}

/// The target's figures over every term and point answered.
fn headline(read: &Read) -> Option<Figures> {
	let t = read.setup.target.as_ref()?;
	Some(read.figures(&t.place_id, &(0..read.setup.terms.len()).collect::<Vec<_>>(), &read.asked()))
}

fn by_term(read: &Read) -> Vec<Figures> {
	let Some(t) = &read.setup.target else { return Vec::new() };
	(0..read.setup.terms.len()).map(|i| read.figures(&t.place_id, &[i], &read.asked())).collect()
}

/// Stops the caller's rank scan: one queued at once, one running at its next request; what it bought is kept.
async fn stop_rank_scan(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Ids(Id { id }): Ids<Id<i64>>) -> ApiResult<NoContent> {
	panel.stop_scan(caller.user_id, id, Timestamp::now()).await??;
	Ok(NoContent)
}

/// Queues the caller's rank scan that ended short again: it asks only what it lacks.
async fn resume_rank_scan(Spends(caller, _): Spends<((ListingAsk, PlaceAsk), MapsAsk), Caller>, State(panel): State<Panel>, Ids(Id { id }): Ids<Id<i64>>) -> ApiResult<NoContent> {
	panel.resume_scan(caller.user_id, id).await??;
	Ok(NoContent)
}

/// Why a request a scan lacks was not bought.
enum Short {
	/// The balance or a quota: the scan ends partial, and a resume asks the rest.
	Unpaid(String),
	/// This request alone: its cell is refused, or a rival reads as unknown.
	Refused(String),
	/// Nothing more is bought until it is fixed.
	Failed(String),
}
impl From<BuyError> for Short {
	fn from(e: BuyError) -> Self {
		match e {
			BuyError::Unpaid(unpaid) => Self::Unpaid(unpaid.why),
			BuyError::Refused(why) => Self::Refused(why),
			BuyError::Run(why) => Self::Failed(why),
			BuyError::Failed(e) => Self::Failed(format!("{e:#}")),
		}
	}
}

/// Scan `scan` run to its end; its id.
async fn run_one(panel: Panel, placement: Placement, scan: Scan) -> i64 {
	let id = scan.id;
	if let Err(e) = ran(&panel, &placement, &scan).await {
		tracing::error!(scan = id, error = format!("{e:#}"), "a rank scan failed");
	}
	id
}

async fn ran(panel: &Panel, p: &Placement, scan: &Scan) -> eyre::Result<()> {
	let run = panel.run_scan(scan).await?;
	let since = scan.started_at;
	let mut kept: HashSet<(usize, usize)> = HashSet::new();
	let mut refused: Vec<(usize, usize, String)> = Vec::new();
	let mut skipped: HashSet<String> = HashSet::new();
	let mut bought: HashSet<String> = HashSet::new();
	//LOOP: a repeated ask errors, and a refused one is not asked again, so it ends once none is lacking
	loop {
		let round = Timestamp::now();
		let setup = scan.setup.clone();
		let lacking = blocking(panel, p, Some(since), move |work| scanned::asks(&setup, work)).await.map_err(|e| eyre::eyre!("{e:?}"))?;
		let lacking: Vec<_> = lacking
			.into_iter()
			.filter(|l| match l.cell {
				Some((t, pt)) => !refused.iter().any(|(rt, rp, _)| (*rt, *rp) == (t, pt)),
				None => !skipped.contains(&l.ask.key().to_string()),
			})
			.collect();
		if lacking.is_empty() {
			break;
		}
		for l in lacking {
			if run.stopping() {
				return run.end(ScanState::Cancelled, Some("stopped by its person")).await;
			}
			let key = l.ask.key().to_string();
			eyre::ensure!(bought.insert(key.clone()), "the scan asked again for {key} once it was bought");
			let outcome = match &l.ask {
				Ask::Pack(at) => match &p.packs {
					Some(packs) => run
						.ours(&l.ask, since, async { Ok(serde_json::to_value(packs.answer(at).await?).expect("a pack serialises")) })
						.await
						.map_err(Short::from),
					None => Err(Short::Failed("no Maps pack source is configured on this server".to_owned())),
				},
				Ask::Answer(a) => match &p.answers {
					Some(answers) => run
						.ours(&l.ask, since, async { Ok(serde_json::to_value(answers.answer(a).await?).expect("an answer serialises")) })
						.await
						.map_err(Short::from),
					None => Err(Short::Failed("no AI answers source is configured on this server".to_owned())),
				},
				Ask::Keywords(_) => unreachable!("a scan asks no keyword data"),
				Ask::Listing { .. } | Ask::Place { .. } => run.listed(&p.listings, &l.ask, round).await.map_err(Short::from),
			};
			match outcome {
				Ok(()) =>
					if l.cell.is_some() {
						let setup = scan.setup.clone();
						let cells = blocking(panel, p, Some(since), move |work| scanned::cells(&setup, work))
							.await
							.map_err(|e| eyre::eyre!("{e:?}"))?;
						for (t, row) in cells.iter().enumerate() {
							for (pt, answer) in row.iter().enumerate() {
								if let Some(a) = answer
									&& kept.insert((t, pt))
								{
									run.answered(t, pt, a).await?;
								}
							}
						}
					},
				Err(Short::Unpaid(why)) => return run.end(ScanState::Partial, Some(&why)).await,
				Err(Short::Refused(why)) => match l.cell {
					Some((t, pt)) => {
						run.refused(t, pt, &why).await?;
						refused.push((t, pt, why));
					}
					None => {
						tracing::warn!(scan = scan.id, key, why, "a rival's description refused: it reads as unknown");
						skipped.insert(key);
					}
				},
				Err(Short::Failed(why)) => {
					run.end(ScanState::Failed, Some(&why)).await?;
					return Err(eyre::eyre!(why).wrap_err("buying a rank scan's request"));
				}
			}
		}
	}
	match refused.first() {
		None => run.end(ScanState::Done, None).await,
		Some((.., why)) => run.end(ScanState::Partial, Some(&format!("{} of its cells refused; the first: {why}", refused.len()))).await,
	}
}
