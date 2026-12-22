//! Rank scans of a person's GBPs (gmaps_scan's scan), kept per GBP: queued here, run by the host
//! through a [`Run`], each cell kept as it answers.
//!
//! ```text
//! start(owner, gmb, setup, via) ─ the GBP on Google (Verified, or Suspended), the setup following its place,
//!                                a listing's Via named, a Maps pack's or AI answers' none, an answer read for
//!                                the GBP's own website ─▶ queued
//! Run ─ each listing and place of its Via (bought.rs), a Maps pack or an AI answer of whoever answers it,
//!       charged at the buy
//!       ─▶ each cell kept as it answers, one refused with why
//!     ─▶ done | partial (a point refused, nothing left within reach) | cancelled | failed
//! ```

use std::{
	collections::{BTreeMap, HashSet},
	sync::{
		Arc, Mutex,
		atomic::{AtomicI64, Ordering},
	},
};

use eyre::WrapErr;
use gmaps_scan_core::{
	Ask, Fields, Via, ai,
	scan::{Answer, Read, Setup, Source},
};
use gmaps_scan_listing::Listings;
use jiff::{SignedDuration, Timestamp};
use sa_core::{gbp::State as GbpState, queries_cache::Scheme};
use sa_wire::prices::{AnswersAsk, Item, ListingAsk, MapsAsk, PlaceAsk, Start, Wallet};
use strum::VariantArray;
use uuid::Uuid;

use crate::{
	Panel, Refused,
	bought::{BuyError, Purse, listing_item, place_item},
	gmbs::Gmb,
	store::{gmbs as gmb_db, rank_scans as db, tokens as ledger},
	tokens::is_open,
};

/// What a schedule's cadence may be, in days.
pub const EVERY_DAYS: [u8; 4] = [1, 7, 14, 30];

/// What actions are read off: a scan of a GBP, its cells, the GBP, and the actions kept of it.
pub struct ScanActions {
	pub scan: Scan,
	pub cells: Vec<Cell>,
	pub gmb: Gmb,
	/// Their JSON as kept, and when written.
	pub kept: Option<(String, Timestamp)>,
}

#[derive(Clone, Debug)]
pub struct Scan {
	pub id: i64,
	/// None: a scan of an area, in a batch, which follows no GBP.
	pub gmb_id: Option<i64>,
	pub by: Uuid,
	pub setup: Setup,
	/// Who answers its listings and places; none for a Maps pack's.
	pub via: Option<Via>,
	/// What it reads is answered since.
	pub started_at: Timestamp,
	pub ended_at: Option<Timestamp>,
	pub state: State,
	/// Why it ended short of done.
	pub why: Option<String>,
	/// Listings and places bought.
	pub searches: i64,
	pub rivals: i64,
	/// Millionths of a dollar charged for those.
	pub spent: i64,
	/// Cells kept: answered or refused.
	pub cells: usize,
	/// The schedule it is a run of.
	pub schedule: Option<i64>,
	/// How much worse its ATRP read than its schedule's run before, that being past the schedule's threshold.
	pub dropped: Option<f64>,
	pub batch: Option<i64>,
}

/// Scans of many at once, as one launcher asked them.
#[derive(Clone, Debug)]
pub struct Batch {
	pub id: i64,
	pub by: Uuid,
	pub kind: BatchKind,
	pub title: String,
	/// A category's (trade gcid, country).
	pub category: Option<(String, String)>,
	pub created_at: Timestamp,
	/// What its launcher left out, and why.
	pub cut: Vec<Cut>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, strum::EnumString, strum::IntoStaticStr, schemars::JsonSchema, serde::Serialize)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
#[schemars(rename = "RankScanBatchKind")]
pub enum BatchKind {
	/// The person's GBPs picked, each on its pin.
	Pins,
	/// One grid with no GBP of theirs, ranking rivals alone.
	Area,
	/// A category's GBPs, on its terms all or none.
	Category,
}

/// A GBP a launcher left out of a batch.
#[derive(Clone, Debug, serde::Deserialize, schemars::JsonSchema, serde::Serialize)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RankScanCut")]
pub struct Cut {
	pub gmb: i64,
	pub name: String,
	pub why: String,
}

/// A setup of a GBP's scanned again every few days, from its person's own decision: its setup locked,
/// so its runs compare point by point.
#[derive(Clone, Debug)]
pub struct Schedule {
	pub id: i64,
	pub gmb_id: i64,
	pub by: Uuid,
	pub setup: Setup,
	/// As a scan's.
	pub via: Option<Via>,
	/// One of [`EVERY_DAYS`].
	pub every_days: u8,
	/// A run whose ATRP is this much worse than the one before raises rank_drop; none raises none.
	pub drop_by: Option<f64>,
	pub created_at: Timestamp,
	pub next_at: Timestamp,
	/// When it stopped, and why.
	pub stopped: Option<(Timestamp, String)>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, strum::EnumString, strum::IntoStaticStr, schemars::JsonSchema, serde::Serialize)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "RankScanState")]
#[strum(serialize_all = "snake_case")]
pub enum State {
	Queued,
	Running,
	/// Every cell answered.
	Done,
	/// Ended with cells Google refused, or nothing left within reach: a resume asks only what it lacks.
	Partial,
	Cancelled,
	Failed,
}

/// What a scan's items cost a person, in millionths of a dollar, and what reaches.
#[derive(Clone, Debug)]
pub struct Prices {
	of: BTreeMap<Item, i64>,
	pub balance: i64,
}
impl Prices {
	/// What `setup` of `via` pays at most for one point's ordering of one term, and for a place it names
	/// (none for a Maps pack, whose ordering describes them); or why it cannot be scanned so.
	pub fn of(&self, setup: &Setup, via: Option<Via>) -> Result<(i64, Option<i64>), String> {
		match (&setup.source, via) {
			(Source::Listing, Some(via)) => {
				let most = gmaps_scan_listing::listing_most(setup.depth, Fields::Ids, via).map_err(|r| r.to_string())?.units;
				let (listing, place) = (Item::from(listing_item(Fields::Ids, via)), Item::from(place_item(via)));
				Ok((self.of[&listing] * i64::from(most), Some(self.of[&place])))
			}
			(Source::MapsPack { .. }, None) => Ok((self.of[&Item::from(MapsAsk::Pack)], None)),
			(Source::Answers { engine, .. }, None) => Ok((self.of[&Item::from(answer_item(engine))], None)),
			(Source::Listing, None) => Err("a listing's scan names who answers it".to_owned()),
			(Source::MapsPack { .. } | Source::Answers { .. }, Some(_)) => Err("a Maps pack or an AI answer is answered by whoever this conductor attached, not a Via".to_owned()),
		}
	}
}

/// One point's answer for one term, or why Google gave none.
#[derive(Clone, Debug)]
pub struct Cell {
	pub term: usize,
	pub point: usize,
	pub answer: Result<Answer, String>,
}

/// A place as Google showed it at one read: its star average and how many reviews it counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
	pub at: Timestamp,
	pub rating: Option<f64>,
	pub reviews: u32,
}

/// A scan being run: what it buys, and what it keeps.
pub struct Run {
	panel: Panel,
	/// As it began.
	of: Scan,
	scan: i64,
	by: Wallet,
	/// Its GBP's gmail, whose Maps key is tried first.
	gmail: Option<i64>,
	counts: Arc<Counts>,
}
impl Run {
	/// A listing or a place the scan lacks, bought for its person of its Via, unless the queries cache holds
	/// one fetched since `fresh_since`; charged at the buy.
	pub async fn listed(&self, listings: &Listings, ask: &Ask, fresh_since: Timestamp) -> Result<(), BuyError> {
		let via = self.of.via.expect("a scan of listings names its Via: checked at its start");
		let label = format!(
			"Rank scan {} · {}",
			self.scan,
			match ask {
				Ask::Place { .. } => "a rival",
				_ => "a point",
			}
		);
		let Some(charged) = self.panel.listed(listings, ask, via, fresh_since, self.gmail, Purse::Of(self.by), &label).await? else {
			return Ok(());
		};
		match ask {
			Ask::Place { .. } => self.counts.rivals.fetch_add(1, Ordering::SeqCst),
			_ => self.counts.searches.fetch_add(1, Ordering::SeqCst),
		};
		self.counts.spent.fetch_add(charged, Ordering::SeqCst);
		let mut tx = self.panel.store.begin_write().await?;
		self.counted(&mut tx).await?;
		tx.commit().await.wrap_err("committing a listing's count")?;
		Ok(())
	}

	/// A Maps pack or an AI answer bought for the scan's person of whatever this conductor attached (`answer`),
	/// unless the queries cache holds one fetched since `since`; charged once it is kept.
	pub async fn ours(&self, ask: &Ask, since: Timestamp, answer: impl Future<Output = Result<serde_json::Value, BuyError>>) -> Result<(), BuyError> {
		let (item, label): (Item, _) = match ask {
			Ask::Pack(_) => (MapsAsk::Pack.into(), format!("Rank scan · Maps pack {}", self.scan)),
			Ask::Answer(a) => (answer_item(&a.engine).into(), format!("Rank scan · AI answer {}", self.scan)),
			Ask::Listing { .. } | Ask::Place { .. } | Ask::Keywords(_) => unreachable!("a scan's listings and places are its Via's"),
		};
		let (_, price) = self.panel.ours(ask, item, self.by, Some(since), &label, answer).await?;
		let Some(price) = price else { return Ok(()) };
		self.counts.searches.fetch_add(1, Ordering::SeqCst);
		self.counts.spent.fetch_add(price, Ordering::SeqCst);
		let mut tx = self.panel.store.begin_write().await?;
		self.counted(&mut tx).await?;
		tx.commit().await.wrap_err("committing an answer's count")?;
		Ok(())
	}

	//@codestyle::skip(swappable-args)
	/// Cell (`term`, `point`) answered, kept with what was bought so far.
	pub async fn answered(&self, term: usize, point: usize, answer: &Answer) -> eyre::Result<()> {
		let mut tx = self.panel.store.begin_write().await?;
		db::answered(&mut tx, self.scan, term, point, answer).await?;
		self.counted(&mut tx).await?;
		tx.commit().await.wrap_err("committing a rank scan's cell")
	}

	//@codestyle::skip(swappable-args)
	/// Cell (`term`, `point`) refused by Google, and why.
	pub async fn refused(&self, term: usize, point: usize, why: &str) -> eyre::Result<()> {
		let mut tx = self.panel.store.begin_write().await?;
		db::refused(&mut tx, self.scan, term, point, why).await?;
		self.counted(&mut tx).await?;
		tx.commit().await.wrap_err("committing a rank scan's refusal")
	}

	/// Its person asked it to stop.
	pub fn stopping(&self) -> bool {
		self.panel.scans.stopping.lock().expect("never poisoned: no panic while held").contains(&self.scan)
	}

	/// Ended `state`, and why when short of done.
	pub async fn end(self, state: State, why: Option<&str>) -> eyre::Result<()> {
		assert!(!matches!(state, State::Queued | State::Running), "an end is no {state:?}");
		assert_eq!(why.is_none(), state == State::Done, "a scan ended short says why, and only one");
		let mut tx = self.panel.store.begin_write().await?;
		self.counted(&mut tx).await?;
		db::set_state(&mut tx, self.scan, state, why, Some(Timestamp::now())).await?;
		if let Some(schedule) = self.of.schedule {
			self.ended_run(&mut tx, schedule, state, why).await?;
		}
		tx.commit().await.wrap_err("committing a rank scan's end")?;
		self.panel.scans.stopping.lock().expect("never poisoned: no panic while held").remove(&self.scan);
		Ok(())
	}

	/// A run of `schedule` ended `state`: a failure told; a drop past the schedule's threshold marked and told.
	async fn ended_run(&self, tx: &mut sqlx::SqliteConnection, schedule: i64, state: State, why: Option<&str>) -> eyre::Result<()> {
		let now = Timestamp::now();
		let s = db::schedule(tx, schedule).await?.ok_or_else(|| eyre::eyre!("rank scan {} of a schedule gone", self.scan))?;
		let name = gmb_db::gmb_of(tx, None, s.gmb_id)
			.await?
			.map(|g| g.name)
			.ok_or_else(|| eyre::eyre!("schedule {schedule} of a GBP gone"))?;
		match state {
			State::Failed => {
				let why = why.expect("a failed scan says why");
				self.panel.tell_rank_scan_failed(tx, s.by, (s.gmb_id, &name), &format!("scan:{}", self.scan), why, now).await
			}
			State::Done | State::Partial => {
				let (Some(drop_by), Some(target)) = (s.drop_by, &s.setup.target) else { return Ok(()) };
				let Some(before) = db::run_before(tx, schedule, self.scan).await? else { return Ok(()) };
				let atrp = |setup: &Setup, cells: Vec<Cell>| {
					let mut kept = vec![vec![None; setup.n()]; setup.terms.len()];
					for c in cells {
						if let Ok(a) = c.answer {
							kept[c.term][c.point] = Some(a);
						}
					}
					let read = Read {
						setup: setup.clone(),
						cells: kept,
						places: Vec::new(),
					};
					read.figures(&target.place_id, &(0..setup.terms.len()).collect::<Vec<_>>(), &read.asked()).atrp
				};
				let (now_atrp, was) = (atrp(&s.setup, db::cells(tx, self.scan).await?), atrp(&before.setup, db::cells(tx, before.id).await?));
				let (Some(now_atrp), Some(was)) = (now_atrp, was) else { return Ok(()) };
				if now_atrp - was < drop_by {
					return Ok(());
				}
				db::set_dropped(tx, self.scan, now_atrp - was).await?;
				self.panel.tell_rank_drop(tx, s.by, s.gmb_id, &name, self.scan, was, now_atrp, now).await
			}
			State::Cancelled => Ok(()),
			State::Queued | State::Running => unreachable!("asserted an end above"),
		}
	}

	async fn counted(&self, tx: &mut sqlx::SqliteConnection) -> eyre::Result<()> {
		let c = &self.counts;
		db::bought(tx, self.scan, c.searches.load(Ordering::SeqCst), c.rivals.load(Ordering::SeqCst), c.spent.load(Ordering::SeqCst)).await
	}
}

/// The scans the host runs, and those asked to stop.
#[derive(Debug, Default)]
pub(crate) struct Scans {
	due: tokio::sync::Notify,
	stopping: Mutex<HashSet<i64>>,
}

impl Panel {
	/// `setup` of the owner's GBP `gmb` over `via`, queued for the host to run.
	pub async fn start_scan(&self, by: Wallet, gmb: i64, setup: Setup, via: Option<Via>, now: Timestamp) -> eyre::Result<Result<Scan, Refused>> {
		let mut tx = self.store.begin_write().await?;
		if let Err(r) = startable(&mut tx, by.user, gmb, &setup, via).await? {
			return Ok(Err(r));
		}
		let id = db::insert(&mut tx, Some(gmb), by, &setup, via, None, None, now).await?;
		let scan = db::scan(&mut tx, id).await?.expect("written above");
		tx.commit().await.wrap_err("committing a rank scan")?;
		self.scans.due.notify_one();
		Ok(Ok(scan))
	}

	/// The owner's GBP `gmb`'s scans, newest first.
	pub async fn scans_of(&self, owner: Uuid, gmb: i64) -> eyre::Result<Result<Vec<Scan>, Refused>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for rank scans")?;
		if gmb_db::gmb_of(&mut conn, Some(owner), gmb).await?.is_none() {
			return Ok(Err(Refused::NotFound));
		}
		Ok(Ok(db::of_gmb(&mut conn, gmb).await?))
	}

	/// The owner's scan `id`, and its cells kept.
	pub async fn scan(&self, owner: Uuid, id: i64) -> eyre::Result<Result<(Scan, Vec<Cell>), Refused>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a rank scan")?;
		let Some(scan) = owned(&mut conn, owner, id).await? else {
			return Ok(Err(Refused::NotFound));
		};
		let cells = db::cells(&mut conn, id).await?;
		Ok(Ok((scan, cells)))
	}

	/// The owner's scan `id` as actions are read off it; 409 one of an area, which follows no GBP.
	pub async fn scan_actions(&self, owner: Uuid, id: i64) -> eyre::Result<Result<ScanActions, Refused>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a rank scan's actions")?;
		let Some(scan) = owned(&mut conn, owner, id).await? else {
			return Ok(Err(Refused::NotFound));
		};
		let Some(gmb) = scan.gmb_id else {
			return Ok(Err(Refused::Conflict("a scan of an area follows no GBP".to_owned())));
		};
		let gmb = gmb_db::gmb_of(&mut conn, Some(owner), gmb).await?.expect("owned: its GBP is the owner's");
		let cells = db::cells(&mut conn, id).await?;
		let kept = db::actions(&mut conn, id).await?;
		Ok(Ok(ScanActions { scan, cells, gmb, kept }))
	}

	/// `body`, the actions read off the owner's scan `id`, kept over those before.
	pub async fn keep_scan_actions(&self, owner: Uuid, id: i64, body: &str, now: Timestamp) -> eyre::Result<Result<(), Refused>> {
		let mut tx = self.store.begin_write().await?;
		if !is_open(&mut tx).await? {
			return Ok(Err(Refused::Closed));
		}
		if owned(&mut tx, owner, id).await?.is_none() {
			return Ok(Err(Refused::NotFound));
		}
		db::keep_actions(&mut tx, id, body, now).await?;
		tx.commit().await.wrap_err("committing a rank scan's actions")?;
		Ok(Ok(()))
	}

	/// The owner's GBP `gmb`, and its place and each of `rivals` as every answer held since `since` described it, by
	/// place id, oldest first, one a moment: its own answer's versions (a place asked, a listing that described it) and
	/// the Maps packs of the GBP's scans that named it, a cell a scan. Reads only what is held.
	pub async fn readings(&self, owner: Uuid, gmb: i64, rivals: &[String], since: Timestamp) -> eyre::Result<Result<(Gmb, BTreeMap<String, Vec<Reading>>), Refused>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for readings")?;
		let Some(g) = gmb_db::gmb_of(&mut conn, Some(owner), gmb).await? else {
			return Ok(Err(Refused::NotFound));
		};
		let places: Vec<&String> = g.place_id.iter().chain(rivals).collect();
		let ever = Timestamp::now() + SignedDuration::from_hours(1); // a version is never fetched in the future
		let reading = |p: &gmaps_scan_core::Place, at: Timestamp| Reading {
			at,
			rating: p.rating,
			reviews: p.reviews,
		};
		let mut out: BTreeMap<String, Vec<Reading>> = BTreeMap::new();
		for &id in &places {
			let key = sa_core::queries_cache::Key::of(&gmaps_scan_core::Key::Place { id: id.clone() }.to_string());
			for v in self.store.query_versions_of(Scheme::Gop, key, since..ever).await? {
				let p: gmaps_scan_core::Place = serde_json::from_value(v.answer).wrap_err_with(|| format!("the place held as {id} is not one"))?;
				out.entry(id.clone()).or_default().push(reading(&p, v.fetched_at));
			}
		}
		for scan in db::of_gmb(&mut conn, gmb).await? {
			if !matches!(scan.setup.source, Source::MapsPack { .. }) || scan.ended_at.is_some_and(|e| e < since) {
				continue;
			}
			let points = scan.setup.points();
			let depth = usize::from(scan.setup.depth);
			let cells: Vec<(usize, usize, Answer)> = db::cells(&mut conn, scan.id)
				.await?
				.into_iter()
				.filter_map(|c| c.answer.ok().map(|a| (c.term, c.point, a)))
				.collect();
			for &id in &places {
				let Some((term, point, a)) = cells.iter().find(|(_, _, a)| a.ids.iter().take(depth).any(|x| x == id)) else {
					continue;
				};
				let at = Timestamp::from_second(i64::try_from(a.fetched_s)?)?;
				if at < since {
					continue;
				}
				let key = sa_core::queries_cache::Key::of(&scan.setup.ask(*term, points[*point].at).key().to_string());
				// a cell keeps its answer's second; its version is the one fetched within it
				let held = self.store.query_versions_of(Scheme::Gop, key, at..at + SignedDuration::from_secs(1)).await?;
				let v = held.last().ok_or_else(|| eyre::eyre!("scan {}'s cell ({term}, {point}) names no version held", scan.id))?;
				let pack: gmaps_scan_core::pack::Pack = serde_json::from_value(v.answer.clone()).wrap_err("a Maps pack held is not one")?;
				let p = pack
					.places
					.iter()
					.find(|p| &p.id == id)
					.ok_or_else(|| eyre::eyre!("scan {}'s cell names {id}, its pack does not", scan.id))?;
				out.entry(id.clone()).or_default().push(reading(p, v.fetched_at));
			}
		}
		for r in out.values_mut() {
			r.sort_by_key(|r| r.at);
			r.dedup_by_key(|r| r.at);
		}
		Ok(Ok((g, out)))
	}

	/// The owner's scans queued or running, each with its GBP's name.
	pub async fn scans_under_way(&self, owner: Uuid) -> eyre::Result<Vec<(Scan, String)>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for rank scans")?;
		let mut out = Vec::new();
		for s in db::unended(&mut conn, Some(owner)).await? {
			let name = match s.gmb_id {
				Some(g) => gmb_db::gmb_of(&mut conn, None, g).await?.ok_or_else(|| eyre::eyre!("rank scan {} of a GBP gone", s.id))?.name,
				None => "an area".to_owned(),
			};
			out.push((s, name));
		}
		Ok(out)
	}

	/// The owner's scan `id` stopped: one queued is cancelled at once, one running at its next request.
	pub async fn stop_scan(&self, owner: Uuid, id: i64, now: Timestamp) -> eyre::Result<Result<(), Refused>> {
		let mut tx = self.store.begin_write().await?;
		let Some(scan) = owned(&mut tx, owner, id).await? else {
			return Ok(Err(Refused::NotFound));
		};
		match scan.state {
			State::Queued => db::set_state(&mut tx, id, State::Cancelled, Some("cancelled before it began"), Some(now)).await?,
			State::Running => {
				self.scans.stopping.lock().expect("never poisoned: no panic while held").insert(id);
			}
			s => return Ok(Err(Refused::Conflict(format!("rank scan {id} is {} already", <&str>::from(s))))),
		}
		tx.commit().await.wrap_err("committing a rank scan's stop")?;
		Ok(Ok(()))
	}

	/// The owner's scan `id` that ended short, queued again from where it began: it asks only what it
	/// lacks, Google's refusals again among it.
	pub async fn resume_scan(&self, owner: Uuid, id: i64) -> eyre::Result<Result<(), Refused>> {
		let mut tx = self.store.begin_write().await?;
		let Some(scan) = owned(&mut tx, owner, id).await? else {
			return Ok(Err(Refused::NotFound));
		};
		if !matches!(scan.state, State::Partial | State::Cancelled | State::Failed) {
			return Ok(Err(Refused::Conflict(format!(
				"rank scan {id} is {}: only one that ended short resumes",
				<&str>::from(scan.state)
			))));
		}
		db::unrefuse(&mut tx, id).await?;
		db::set_state(&mut tx, id, State::Queued, None, None).await?;
		tx.commit().await.wrap_err("committing a rank scan's resume")?;
		self.scans.due.notify_one();
		Ok(Ok(()))
	}

	/// `setup` of the owner's GBP `gmb` over `via` scanned every `every_days`, its first run now; `drop_by` the
	/// ATRP worsening that raises rank_drop, none for no alert, as the person chose.
	#[expect(clippy::too_many_arguments, reason = "each is the schedule's")]
	pub async fn schedule_scan(
		&self,
		owner: Uuid,
		gmb: i64,
		setup: Setup,
		via: Option<Via>,
		every_days: u8,
		drop_by: Option<f64>,
		now: Timestamp,
	) -> eyre::Result<Result<Schedule, Refused>> {
		if !EVERY_DAYS.contains(&every_days) {
			return Ok(Err(Refused::Invalid(format!("every {every_days} days is not one of {EVERY_DAYS:?}"))));
		}
		if drop_by.is_some_and(|d| !(d.is_finite() && d > 0.)) {
			return Ok(Err(Refused::Invalid(format!("a drop of {drop_by:?} is not a positive number of places"))));
		}
		let mut tx = self.store.begin_write().await?;
		if let Err(r) = startable(&mut tx, owner, gmb, &setup, via).await? {
			return Ok(Err(r));
		}
		let mut s = Schedule {
			id: 0,
			gmb_id: gmb,
			by: owner,
			setup,
			via,
			every_days,
			drop_by,
			created_at: now,
			next_at: now,
			stopped: None,
		};
		s.id = db::insert_schedule(&mut tx, &s).await?;
		tx.commit().await.wrap_err("committing a rank scan schedule")?;
		self.scans.due.notify_one();
		Ok(Ok(s))
	}

	/// The owner's GBP `gmb`'s schedules, newest first, stopped ones too.
	pub async fn schedules_of(&self, owner: Uuid, gmb: i64) -> eyre::Result<Result<Vec<Schedule>, Refused>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for rank scan schedules")?;
		if gmb_db::gmb_of(&mut conn, Some(owner), gmb).await?.is_none() {
			return Ok(Err(Refused::NotFound));
		}
		Ok(Ok(db::schedules_of(&mut conn, gmb).await?))
	}

	/// The owner's schedule `id` stopped: no run more; one under way runs on.
	pub async fn stop_schedule(&self, owner: Uuid, id: i64, now: Timestamp) -> eyre::Result<Result<(), Refused>> {
		let mut tx = self.store.begin_write().await?;
		let Some(s) = db::schedule(&mut tx, id).await? else {
			return Ok(Err(Refused::NotFound));
		};
		if gmb_db::gmb_of(&mut tx, Some(owner), s.gmb_id).await?.is_none() {
			return Ok(Err(Refused::NotFound));
		}
		if s.stopped.is_some() {
			return Ok(Err(Refused::Conflict(format!("rank scan schedule {id} is stopped already"))));
		}
		db::stop_schedule(&mut tx, id, "stopped by its person", now).await?;
		tx.commit().await.wrap_err("committing a rank scan schedule's stop")?;
		Ok(Ok(()))
	}

	/// Of the owner's GBPs, each whose latest scheduled run dropped: that run.
	pub async fn rank_drops(&self, owner: Uuid) -> eyre::Result<Vec<Scan>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for rank drops")?;
		db::drops(&mut conn, owner).await
	}

	/// Each schedule due by `now` run: its scan queued, its next run set; one its GBP can no longer be
	/// scanned for, or whose person cannot afford a run's first searches, stopped and its person told.
	/// When the next is due.
	pub async fn run_schedules(&self, now: Timestamp) -> eyre::Result<Option<Timestamp>> {
		let mut rooms = BTreeMap::new();
		let due = {
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection for the rank scan schedules due")?;
			db::schedules_due(&mut conn, now).await?
		};
		for s in &due {
			// r[impl wallet.automated]
			let by = Wallet {
				user: s.by,
				start: Start::Automation,
			};
			if let std::collections::btree_map::Entry::Vacant(e) = rooms.entry(by) {
				e.insert(self.room(by).await?);
			}
		}
		let mut tx = self.store.begin_write().await?;
		let due = db::schedules_due(&mut tx, now).await?;
		let prices = prices(&mut tx).await?;
		for s in &due {
			let by = Wallet {
				user: s.by,
				start: Start::Automation,
			};
			let Some(room) = rooms.get(&by) else { continue }; // made due since its read: the next run takes it
			let name = gmb_db::gmb_of(&mut tx, None, s.gmb_id)
				.await?
				.map(|g| g.name)
				.ok_or_else(|| eyre::eyre!("schedule {} of a GBP gone", s.id))?;
			let reach = room.reach(&mut tx, &self.renewal, now).await?;
			let stopped = match (startable(&mut tx, s.by, s.gmb_id, &s.setup, s.via).await?, first_cost(&prices, &s.setup, s.via)) {
				(Err(r), _) => Some(r.to_string()),
				(Ok(()), Err(why)) => Some(why),
				(Ok(()), Ok(cost)) if reach.total() < cost => Some(format!("a run: {}", room.short(&reach, cost))),
				(Ok(()), Ok(_)) => None,
			};
			if let Some(why) = stopped {
				db::stop_schedule(&mut tx, s.id, &why, now).await?;
				self.tell_rank_scan_failed(&mut tx, s.by, (s.gmb_id, &name), &format!("schedule:{}", s.id), &why, now).await?;
				continue;
			}
			db::insert(&mut tx, Some(s.gmb_id), by, &s.setup, s.via, Some(s.id), None, now).await?;
			let after = s.next_at + SignedDuration::from_hours(24 * i64::from(s.every_days));
			db::set_next(
				&mut tx,
				s.id,
				if after > now {
					after
				} else {
					now + SignedDuration::from_hours(24 * i64::from(s.every_days))
				},
			)
			.await?;
		}
		let next = db::next_due(&mut tx).await?;
		tx.commit().await.wrap_err("committing the rank scan schedules run")?;
		if !due.is_empty() {
			self.scans.due.notify_one();
		}
		Ok(next)
	}

	/// `scans` of the owner's (each of a GBP of theirs, or of an area in an area batch) queued as one batch,
	/// each over `via`; all or none: refused when one cannot be scanned, or when their first searches cost more
	/// than the owner holds. `cut` is what their launcher left out, kept to say so.
	#[expect(clippy::too_many_arguments, reason = "each is the batch's")]
	pub async fn start_batch(
		&self,
		by: Wallet,
		kind: BatchKind,
		title: String,
		category: Option<(String, String)>,
		scans: Vec<(Option<i64>, Setup)>,
		via: Option<Via>,
		cut: Vec<Cut>,
		now: Timestamp,
	) -> eyre::Result<Result<(Batch, Vec<Scan>), Refused>> {
		if scans.is_empty() {
			return Ok(Err(Refused::Invalid("a batch scans something".to_owned())));
		}
		if title.trim().is_empty() || category.is_some() != (kind == BatchKind::Category) {
			return Ok(Err(Refused::Invalid(format!("a {} batch's title {title:?} or category {category:?}", <&str>::from(kind)))));
		}
		let owner = by.user;
		let room = self.room(by).await?;
		let mut tx = self.store.begin_write().await?;
		let prices = prices(&mut tx).await?;
		let mut cost = 0;
		for (gmb, setup) in &scans {
			match (gmb, kind) {
				(Some(g), BatchKind::Pins | BatchKind::Category) =>
					if let Err(r) = startable(&mut tx, owner, *g, setup, via).await? {
						return Ok(Err(r));
					},
				(None, BatchKind::Area) => {
					if let Err(e) = setup.check() {
						return Ok(Err(Refused::Invalid(e.to_string())));
					}
					if setup.target.is_some() || scans.len() != 1 {
						return Ok(Err(Refused::Invalid("an area's batch is one scan, following no one".to_owned())));
					}
				}
				_ =>
					return Ok(Err(Refused::Invalid(format!(
						"a {} batch scans {}",
						<&str>::from(kind),
						if gmb.is_some() { "no GBP" } else { "GBPs alone" }
					)))),
			}
			cost += match first_cost(&prices, setup, via) {
				Ok(c) => c,
				Err(why) => return Ok(Err(Refused::Invalid(why))),
			};
		}
		let reach = room.reach(&mut tx, &self.renewal, now).await?;
		if reach.total() < cost {
			return Ok(Err(Refused::Unaffordable(format!("the batch's first searches: {}; or cut it to fit", room.short(&reach, cost)))));
		}
		let mut b = Batch {
			id: 0,
			by: owner,
			kind,
			title,
			category,
			created_at: now,
			cut,
		};
		b.id = db::insert_batch(&mut tx, &b).await?;
		let mut out = Vec::with_capacity(scans.len());
		for (gmb, setup) in &scans {
			let id = db::insert(&mut tx, *gmb, by, setup, via, None, Some(b.id), now).await?;
			out.push(db::scan(&mut tx, id).await?.expect("written above"));
		}
		tx.commit().await.wrap_err("committing a rank scan batch")?;
		self.scans.due.notify_one();
		Ok(Ok((b, out)))
	}

	/// The owner's batch `id`, and its scans.
	pub async fn batch(&self, owner: Uuid, id: i64) -> eyre::Result<Result<(Batch, Vec<Scan>), Refused>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a rank scan batch")?;
		let Some(b) = db::batch(&mut conn, id).await?.filter(|b| b.by == owner) else {
			return Ok(Err(Refused::NotFound));
		};
		let scans = db::of_batch(&mut conn, id).await?;
		Ok(Ok((b, scans)))
	}

	/// The owner's batches, newest first.
	pub async fn batches(&self, owner: Uuid) -> eyre::Result<Vec<Batch>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for rank scan batches")?;
		db::batches(&mut conn, owner).await
	}

	/// What a scan's items cost `by` on our accounts, and what reaches.
	pub async fn scan_prices(&self, by: Wallet) -> eyre::Result<Prices> {
		let room = self.room(by).await?;
		let mut tx = self.store.begin_write().await?;
		let mut prices = prices(&mut tx).await?;
		prices.balance = room.reach(&mut tx, &self.renewal, Timestamp::now()).await?.total();
		tx.commit().await.wrap_err("committing a renewal")?;
		Ok(prices)
	}

	/// Every scan queued or running: the host's to run, oldest first.
	pub async fn scans_due(&self) -> eyre::Result<Vec<Scan>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for rank scans")?;
		db::unended(&mut conn, None).await
	}

	/// Until a scan is queued.
	pub async fn scan_queued(&self) {
		self.scans.due.notified().await;
	}

	/// Scan `scan` running, its buys counted from what it bought before.
	pub async fn run_scan(&self, scan: &Scan) -> eyre::Result<Run> {
		let mut tx = self.store.begin_write().await?;
		db::set_state(&mut tx, scan.id, State::Running, None, None).await?;
		let start = db::started(&mut tx, scan.id).await?;
		let gmail = match scan.gmb_id {
			Some(g) =>
				gmb_db::gmb_of(&mut tx, None, g)
					.await?
					.ok_or_else(|| eyre::eyre!("rank scan {} of a GBP gone", scan.id))?
					.gmail_id,
			None => None,
		};
		tx.commit().await.wrap_err("committing a rank scan's run")?;
		Ok(Run {
			panel: self.clone(),
			of: scan.clone(),
			scan: scan.id,
			by: Wallet { user: scan.by, start },
			gmail,
			counts: Arc::new(Counts {
				searches: AtomicI64::new(scan.searches),
				rivals: AtomicI64::new(scan.rivals),
				spent: AtomicI64::new(scan.spent),
			}),
		})
	}
}

/// What a run of `setup` over `via` costs at most for its first round, at `prices`; or why it cannot be scanned so.
fn first_cost(prices: &Prices, setup: &Setup, via: Option<Via>) -> Result<i64, String> {
	let (point, _) = prices.of(setup, via)?;
	Ok(point * i64::try_from(setup.searches().first).expect("a scan asks under 2^63 searches"))
}

/// Every item a scan buys, priced; no balance read.
async fn prices(tx: &mut sqlx::SqliteConnection) -> eyre::Result<Prices> {
	let mut of = BTreeMap::new();
	for item in ListingAsk::VARIANTS
		.iter()
		.map(|l| Item::from(*l))
		.chain(PlaceAsk::VARIANTS.iter().map(|p| Item::from(*p)))
		.chain([MapsAsk::Pack.into()])
		.chain(AnswersAsk::VARIANTS.iter().map(|a| Item::from(*a)))
	{
		of.insert(item, ledger::rate(tx, item).await?.price());
	}
	Ok(Prices { of, balance: 0 })
}

/// Why `owner` cannot scan `setup` of their GBP `gmb` over `via` now, if they cannot.
async fn startable(tx: &mut sqlx::SqliteConnection, owner: Uuid, gmb: i64, setup: &Setup, via: Option<Via>) -> eyre::Result<Result<(), Refused>> {
	if let Err(e) = setup.check() {
		return Ok(Err(Refused::Invalid(e.to_string())));
	}
	match (&setup.source, via) {
		(Source::Listing, Some(_)) | (Source::MapsPack { .. } | Source::Answers { .. }, None) => {}
		(Source::Listing, None) => return Ok(Err(Refused::Invalid("a listing's scan names who answers it: its via".to_owned()))),
		(Source::MapsPack { .. } | Source::Answers { .. }, Some(_)) => return Ok(Err(Refused::Invalid("a Maps pack's or AI answers' scan names no via".to_owned()))),
	}
	let Some(target) = &setup.target else {
		return Ok(Err(Refused::Invalid("a GBP's scan follows it: its setup names it as its target".to_owned())));
	};
	if !is_open(tx).await? {
		return Ok(Err(Refused::Closed));
	}
	let Some(g) = gmb_db::gmb_of(tx, Some(owner), gmb).await? else {
		return Ok(Err(Refused::NotFound));
	};
	match g.state {
		GbpState::Draft | GbpState::Verifying => return Ok(Err(Refused::Conflict(format!("{} is not in the pack until Google verifies it", g.name)))),
		GbpState::Verified | GbpState::Suspended => {}
	}
	if g.place_id.as_deref() != Some(target.place_id.as_str()) {
		return Ok(Err(Refused::Invalid(format!(
			"a scan of {} follows its place {:?}, not {:?}",
			g.name, g.place_id, target.place_id
		))));
	}
	if matches!(setup.source, Source::Answers { .. }) && target.site != g.website {
		return Ok(Err(Refused::Invalid(format!(
			"AI answers of {} are read for its website {:?}, not {:?}",
			g.name, g.website, target.site
		))));
	}
	Ok(Ok(()))
}

/// What an answer of `engine` is bought as.
fn answer_item(engine: &ai::Engine) -> AnswersAsk {
	match engine {
		ai::Engine::ChatGpt { .. } => AnswersAsk::ChatGpt,
		ai::Engine::Gemini => AnswersAsk::Gemini,
		ai::Engine::Perplexity { .. } => AnswersAsk::Perplexity,
		ai::Engine::AiMode => AnswersAsk::AiMode,
		ai::Engine::AiOverview => AnswersAsk::AiOverview,
	}
}

/// The scan's own owner's scan `id`.
async fn owned(conn: &mut sqlx::SqliteConnection, owner: Uuid, id: i64) -> eyre::Result<Option<Scan>> {
	let Some(scan) = db::scan(conn, id).await? else { return Ok(None) };
	Ok(match scan.gmb_id {
		Some(g) => gmb_db::gmb_of(conn, Some(owner), g).await?.map(|_| scan),
		None => (scan.by == owner).then_some(scan),
	})
}

/// What a run bought, and charged.
#[derive(Debug)]
struct Counts {
	searches: AtomicI64,
	rivals: AtomicI64,
	spent: AtomicI64,
}
