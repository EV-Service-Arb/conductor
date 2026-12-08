//! Rank scans (`sa_panel::scans`) under `/api/v1`, and the worker `serve` runs them with.
//!
//! ```text
//! POST /scans/quote ────────── what a setup asks, at the caller's prices, against their balance
//! POST /gmbs/{id}/scans ─────── queued ─▶ run: asks since it began ─▶ each bought ─▶ its cells kept as answered
//! GET  /scans/{id} ──────────── its read: the setup, every cell kept, the places they name (their details held)
//! POST /scans/{id}/stop|resume  GET /scans: those under way, the hotbar's
//! ```

use std::collections::HashSet;

use axum::{Extension, Json, extract::State, http::Method, response::NoContent};
use ev_lib::api::{Body, Created, Ids, JsonSchema, Refusal};
use futures::{StreamExt, stream::FuturesUnordered};
use gmaps_scan::scan as scanned;
use gmaps_scan_core::{
	Ask, Searches,
	scan::{Device, Figures, Read, Setup, Source},
};
use jiff::Timestamp;
use sa_panel::{
	Panel,
	scans::{Cell, Scan, State as ScanState},
	serp::SerpError,
};
use sa_wire::prices::{DataForSeoTask, PlacesRequest, Spends};
use serde::Serialize;

use crate::{
	api::{ApiResult, Code, Id},
	http::{ApiRoute, ApiState, SLOW, USER},
	placement::{Placement, blocking, connected},
	signin::Caller,
};

/// Scans run at once: each its requests one at a time.
const AT_ONCE: usize = 4;

#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "RankScan")]
pub(crate) struct ScanDto {
	id: i64,
	gmb_id: i64,
	setup: Setup,
	/// What makes two scans comparable point by point.
	setup_id: String,
	state: ScanState,
	/// RFC 3339: what it reads is answered since.
	started_at: String,
	ended_at: Option<String>,
	/// Why it ended short of done.
	why: Option<String>,
	/// Bought on the rotation, each charged at the buy.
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

/// What a setup asks, at the caller's prices on the rotation: their own Maps keys cost nothing.
#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "RankScanQuote")]
pub(crate) struct QuoteDto {
	/// Places searches, or Maps SERPs.
	searches: Searches,
	/// Tokens, each: a Places search's, or a Maps SERP's.
	search: i64,
	/// A rival's details, bought once whatever scan names it first; none for the Maps pack, whose SERP
	/// describes them.
	rival: Option<i64>,
	balance: i64,
}

/// Why each source cannot be scanned on this conductor, when it cannot.
#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "RankScanSources")]
pub(crate) struct SourcesDto {
	places: Option<String>,
	maps_pack: Option<String>,
}

pub(crate) fn routes() -> Vec<ApiRoute> {
	use Method as M;
	vec![
		ApiRoute::new(M::GET, "/gmbs/{id}/scans", USER, rank_scans),
		ApiRoute::new(M::POST, "/gmbs/{id}/scans", USER, start_rank_scan),
		ApiRoute::new(M::POST, "/scans/quote", USER, quote_rank_scan),
		ApiRoute::new(M::GET, "/scans/sources", USER, rank_scan_sources),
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

/// Queues a rank scan of the caller's GBP, its setup following the GBP's place; run at once, each
/// request bought on the caller's keys, else charged at the buy.
///
/// 400 a setup no scan could be asked with, or one following another place; 404 no such GBP; 409
/// a GBP not on Google yet (Draft, Verifying).
async fn start_rank_scan(
	Spends(caller, _): Spends<(PlacesRequest, DataForSeoTask), Caller>,
	State(s): State<ApiState>,
	Ids(Id { id }): Ids<Id<i64>>,
	Body(setup): Body<Setup>,
) -> ApiResult<Created<ScanDto>> {
	if let Some(why) = unavailable(&s, &setup.source) {
		return Err(Refusal::new(Code::Unavailable, why));
	}
	let scan = s.sign_in.panel.start_scan(caller.user_id, id, setup, Timestamp::now()).await??;
	tracing::info!(user_id = %caller.user_id, gmb = id, scan = scan.id, "rank scan queued");
	Ok(Created(scan.into()))
}

/// What a setup asks, and at what the caller pays; buys nothing.
async fn quote_rank_scan(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Body(setup): Body<Setup>) -> ApiResult<Json<QuoteDto>> {
	setup.check().map_err(|e| Refusal::new(Code::BadRequest, e.to_string()))?;
	let p = panel.scan_prices(caller.user_id).await?;
	let (search, rival) = match setup.source {
		Source::Places => (p.search, Some(p.rival)),
		Source::MapsPack { .. } => (p.serp, None),
	};
	Ok(Json(QuoteDto {
		searches: setup.searches(),
		search,
		rival,
		balance: p.balance,
	}))
}

/// Why each source cannot be scanned here, when it cannot: the launcher shows it beside the source.
async fn rank_scan_sources(State(s): State<ApiState>) -> ApiResult<Json<SourcesDto>> {
	Ok(Json(SourcesDto {
		places: unavailable(&s, &Source::Places),
		maps_pack: unavailable(
			&s,
			&Source::MapsPack {
				zoom: 15,
				device: Device::Mobile,
				language: "en".to_owned(),
			},
		),
	}))
}

/// Why `source` cannot be scanned here, when it cannot.
fn unavailable(s: &ApiState, source: &Source) -> Option<String> {
	let Some(p) = &s.placement else {
		return Some("placement is not connected: scans read through its work dir".to_owned());
	};
	match (source, p.maps_pack.as_ref()) {
		(Source::Places, _) | (Source::MapsPack { .. }, Ok(_)) => None,
		(Source::MapsPack { .. }, Err(why)) => Some(why.clone()),
	}
}

/// The caller's rank scans queued or running.
async fn rank_scans_under_way(State(panel): State<Panel>, Extension(caller): Extension<Caller>) -> ApiResult<Json<UnderWaysDto>> {
	let scans = panel.scans_under_way(caller.user_id).await?;
	Ok(Json(UnderWaysDto {
		scans: scans.into_iter().map(|(scan, gmb)| UnderWayDto { scan: scan.into(), gmb }).collect(),
	}))
}

/// The caller's rank scan as read so far: every cell kept, the places they name whose details are held.
///
/// 503 while placement is not connected: a place's details are read through its work dir.
async fn rank_scan(State(s): State<ApiState>, Extension(caller): Extension<Caller>, Ids(Id { id }): Ids<Id<i64>>) -> ApiResult<Json<ReadDto>> {
	let (scan, kept) = s.sign_in.panel.scan(caller.user_id, id).await??;
	let p = connected(&s)?.clone();
	let mut cells = vec![vec![None; scan.setup.n()]; scan.setup.terms.len()];
	let mut refused = Vec::new();
	for Cell { term, point, answer } in kept {
		match answer {
			Ok(a) => cells[term][point] = Some(a),
			Err(why) => refused.push(RefusedDto { term, point, why }),
		}
	}
	let setup = scan.setup.clone();
	let (places, cells) = blocking(&s.sign_in.panel, &p, None, move |work| Ok((scanned::places(&setup, &cells, work)?, cells))).await?;
	let read = Read {
		setup: scan.setup.clone(),
		cells,
		places,
	};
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
async fn resume_rank_scan(Spends(caller, _): Spends<(PlacesRequest, DataForSeoTask), Caller>, State(panel): State<Panel>, Ids(Id { id }): Ids<Id<i64>>) -> ApiResult<NoContent> {
	panel.resume_scan(caller.user_id, id).await??;
	Ok(NoContent)
}

/// Runs every scan queued, a few at once, until `shutdown`; one running when it comes resumes at the next start.
pub async fn run(panel: Panel, placement: Placement, mut shutdown: tokio::sync::watch::Receiver<bool>) {
	let mut running = FuturesUnordered::new();
	let mut ids: HashSet<i64> = HashSet::new();
	//LOOP: runs until shutdown
	loop {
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
			_ = shutdown.changed() => return,
		}
	}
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
impl From<sa_places::Error> for Short {
	fn from(e: sa_places::Error) -> Self {
		match e {
			sa_places::Error::Unpaid(why) => Self::Unpaid(why),
			e @ sa_places::Error::Exhausted(_) => Self::Unpaid(format!("Google's quota: {e}")),
			sa_places::Error::Api { status, body, .. } => Self::Refused(format!("Google refused it: {status} {body}")),
			e => Self::Failed(e.to_string()),
		}
	}
}
impl From<SerpError> for Short {
	fn from(e: SerpError) -> Self {
		match e {
			SerpError::Unpaid(why) => Self::Unpaid(why),
			e @ SerpError::Refused(_) => Self::Refused(e.to_string()),
			SerpError::Failed(e) => Self::Failed(format!("{e:#}")),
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
	let mut bought: HashSet<(String, String)> = HashSet::new();
	//LOOP: a repeated request errors, and a refused one is not asked again, so it ends once none is lacking
	loop {
		let setup = scan.setup.clone();
		let lacking = blocking(panel, p, Some(since), move |work| scanned::asks(&setup, work)).await.map_err(|e| eyre::eyre!("{e:?}"))?;
		let lacking: Vec<_> = lacking
			.into_iter()
			.filter(|l| match l.cell {
				Some((t, pt)) => !refused.iter().any(|(rt, rp, _)| (*rt, *rp) == (t, pt)),
				None => !skipped.contains(&l.ask.url()),
			})
			.collect();
		if lacking.is_empty() {
			break;
		}
		for l in lacking {
			if run.stopping() {
				return run.end(ScanState::Cancelled, Some("stopped by its person")).await;
			}
			let (url, body) = (l.ask.url(), l.ask.body().to_owned());
			eyre::ensure!(bought.insert((url.clone(), body.clone())), "the scan asked again for {url} {body} once it was bought");
			let outcome = match &l.ask {
				Ask::Serp { .. } => match p.maps_pack.as_ref() {
					Ok(dfs) => run.serp(dfs, &url, &body, since).await.map_err(Short::from),
					Err(why) => Err(Short::Failed(why.clone())),
				},
				Ask::Search { .. } | Ask::Details { .. } => {
					let (method, sku, subject) = match &l.ask {
						Ask::Details { .. } => ("GET", PlacesRequest::Rival, "a scan's rival"),
						_ => ("POST", PlacesRequest::Ids, "a scan's point"),
					};
					let gop = sa_places::Gop {
						method,
						url: &url,
						mask: l.ask.mask(),
						body: &body,
						sku,
						subject,
					};
					run.buy(gop, since).await.map_err(Short::from)
				}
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
						tracing::warn!(scan = scan.id, url, why, "a rival's details refused: it reads as unknown");
						skipped.insert(url);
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
