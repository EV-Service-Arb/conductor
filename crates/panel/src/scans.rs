//! Rank scans of a person's GBPs (gmaps_scan's scan), kept per GBP: queued here, run by the host
//! through a [`Run`], each cell kept as it answers.
//!
//! ```text
//! start(owner, gmb, setup) ─ the GBP on Google (Verified, or Suspended), the setup following its place ─▶ queued
//! Run ─ each request on the owner's keys, its GBP's gmail's first, else the rotation, charged at the buy
//!       (places.ids, places.rival) ─▶ each cell kept as it answers, one Google refused with why
//!     ─▶ done | partial (a point refused, the balance spent) | cancelled | failed
//! ```

use std::{
	collections::HashSet,
	sync::{
		Arc, Mutex,
		atomic::{AtomicI64, Ordering},
	},
};

use eyre::WrapErr;
use gmaps_scan_core::scan::{Answer, Read, Setup, Source};
use jiff::{SignedDuration, Timestamp};
use sa_core::gbp::State as GbpState;
use sa_places::{Bought, Hold, Pending, Purse};
use sa_core::{
	prices::Rate,
	queries_cache::{Claim, Key, Put, Scheme, gop},
	usage::{Bill, Billed},
};
use sa_places::QueriesCache;
use sa_wire::prices::{DataForSeoTask, Item, PlacesRequest, Spender};
use uuid::Uuid;

use crate::{
	Panel, Refused,
	connections::Tokens,
	serp::{DataForSeo, SerpError},
	store::{
		gmbs as gmb_db, rank_scans as db,
		tokens::{self as ledger, Charged, Entry, Kind},
	},
	tokens::is_open,
};

/// The ledger's name for what DataForSEO charges.
const DATAFORSEO: &str = "dataforseo";

#[derive(Clone, Debug)]
pub struct Scan {
	pub id: i64,
	/// None: a scan of an area, in a batch, which follows no GBP.
	pub gmb_id: Option<i64>,
	pub by: Uuid,
	pub setup: Setup,
	/// What it reads is answered since.
	pub started_at: Timestamp,
	pub ended_at: Option<Timestamp>,
	pub state: State,
	/// Why it ended short of done.
	pub why: Option<String>,
	/// Bought on the rotation.
	pub searches: i64,
	pub rivals: i64,
	/// Tokens charged for those.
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

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize, schemars::JsonSchema, strum::EnumString, strum::IntoStaticStr)]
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
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, schemars::JsonSchema)]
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
	/// One of [`EVERY_DAYS`].
	pub every_days: u8,
	/// A run whose ATRP is this much worse than the one before raises rank_drop; none raises none.
	pub drop_by: Option<f64>,
	pub created_at: Timestamp,
	pub next_at: Timestamp,
	/// When it stopped, and why.
	pub stopped: Option<(Timestamp, String)>,
}

/// What a schedule's cadence may be, in days.
pub const EVERY_DAYS: [u8; 4] = [1, 7, 14, 30];

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, schemars::JsonSchema, strum::EnumString, strum::IntoStaticStr)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "RankScanState")]
#[strum(serialize_all = "snake_case")]
pub enum State {
	Queued,
	Running,
	/// Every cell answered.
	Done,
	/// Ended with cells Google refused, or the balance spent: a resume asks only what it lacks.
	Partial,
	Cancelled,
	Failed,
}

/// In tokens.
#[derive(Clone, Copy, Debug)]
pub struct Prices {
	pub search: i64,
	pub rival: i64,
	/// A Maps pack scan's point.
	pub serp: i64,
	pub balance: i64,
}

/// One point's answer for one term, or why Google gave none.
#[derive(Clone, Debug)]
pub struct Cell {
	pub term: usize,
	pub point: usize,
	pub answer: Result<Answer, String>,
}

/// The scans the host runs, and those asked to stop.
#[derive(Debug, Default)]
pub(crate) struct Scans {
	due: tokio::sync::Notify,
	stopping: Mutex<HashSet<i64>>,
}

impl Panel {
	/// `setup` of the owner's GBP `gmb`, queued for the host to run.
	pub async fn start_scan(&self, owner: Uuid, gmb: i64, setup: Setup, now: Timestamp) -> eyre::Result<Result<Scan, Refused>> {
		let mut tx = self.store.begin_write().await?;
		if let Err(r) = startable(&mut tx, owner, gmb, &setup).await? {
			return Ok(Err(r));
		}
		let id = db::insert(&mut tx, Some(gmb), owner, &setup, None, None, now).await?;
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

	/// `setup` of the owner's GBP `gmb` scanned every `every_days`, its first run now; `drop_by` the ATRP
	/// worsening that raises rank_drop, none for no alert, as the person chose.
	pub async fn schedule_scan(&self, owner: Uuid, gmb: i64, setup: Setup, every_days: u8, drop_by: Option<f64>, now: Timestamp) -> eyre::Result<Result<Schedule, Refused>> {
		if !EVERY_DAYS.contains(&every_days) {
			return Ok(Err(Refused::Invalid(format!("every {every_days} days is not one of {EVERY_DAYS:?}"))));
		}
		if drop_by.is_some_and(|d| !(d.is_finite() && d > 0.)) {
			return Ok(Err(Refused::Invalid(format!("a drop of {drop_by:?} is not a positive number of places"))));
		}
		let mut tx = self.store.begin_write().await?;
		if let Err(r) = startable(&mut tx, owner, gmb, &setup).await? {
			return Ok(Err(r));
		}
		let mut s = Schedule {
			id: 0,
			gmb_id: gmb,
			by: owner,
			setup,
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
		let mut tx = self.store.begin_write().await?;
		let due = db::schedules_due(&mut tx, now).await?;
		for s in &due {
			let name = gmb_db::gmb_of(&mut tx, None, s.gmb_id).await?.map(|g| g.name).ok_or_else(|| eyre::eyre!("schedule {} of a GBP gone", s.id))?;
			let price = match s.setup.source {
				Source::Places => ledger::rate(&mut tx, PlacesRequest::Ids.into()).await?.price(),
				Source::MapsPack { .. } => ledger::rate(&mut tx, DataForSeoTask::MapsSerp.into()).await?.price(),
			};
			let cost = price * i64::try_from(s.setup.searches().first)?;
			let balance = ledger::renewed(&mut tx, s.by, now, &self.renewal).await?;
			let stopped = match startable(&mut tx, s.by, s.gmb_id, &s.setup).await? {
				Err(r) => Some(r.to_string()),
				Ok(()) if balance < cost => Some(format!("a run costs {cost} tokens and you hold {balance}")),
				Ok(()) => None,
			};
			if let Some(why) = stopped {
				db::stop_schedule(&mut tx, s.id, &why, now).await?;
				self.tell_rank_scan_failed(&mut tx, s.by, s.gmb_id, &name, &format!("schedule:{}", s.id), &why, now).await?;
				continue;
			}
			db::insert(&mut tx, Some(s.gmb_id), s.by, &s.setup, Some(s.id), None, now).await?;
			let after = s.next_at + SignedDuration::from_hours(24 * i64::from(s.every_days));
			db::set_next(&mut tx, s.id, if after > now { after } else { now + SignedDuration::from_hours(24 * i64::from(s.every_days)) }).await?;
		}
		let next = db::next_due(&mut tx).await?;
		tx.commit().await.wrap_err("committing the rank scan schedules run")?;
		if !due.is_empty() {
			self.scans.due.notify_one();
		}
		Ok(next)
	}

	/// `scans` of the owner's (each of a GBP of theirs, or of an area in an area batch) queued as one batch;
	/// all or none: refused when one cannot be scanned, or when their first searches cost more than the
	/// owner holds. `cut` is what their launcher left out, kept to say so.
	#[expect(clippy::too_many_arguments, reason = "each is the batch's")]
	pub async fn start_batch(
		&self,
		owner: Uuid,
		kind: BatchKind,
		title: String,
		category: Option<(String, String)>,
		scans: Vec<(Option<i64>, Setup)>,
		cut: Vec<Cut>,
		now: Timestamp,
	) -> eyre::Result<Result<(Batch, Vec<Scan>), Refused>> {
		if scans.is_empty() {
			return Ok(Err(Refused::Invalid("a batch scans something".to_owned())));
		}
		if title.trim().is_empty() || category.is_some() != (kind == BatchKind::Category) {
			return Ok(Err(Refused::Invalid(format!("a {} batch's title {title:?} or category {category:?}", <&str>::from(kind)))));
		}
		let mut tx = self.store.begin_write().await?;
		let mut cost = 0;
		for (gmb, setup) in &scans {
			match (gmb, kind) {
				(Some(g), BatchKind::Pins | BatchKind::Category) => {
					if let Err(r) = startable(&mut tx, owner, *g, setup).await? {
						return Ok(Err(r));
					}
				}
				(None, BatchKind::Area) => {
					if let Err(e) = setup.check() {
						return Ok(Err(Refused::Invalid(e.to_string())));
					}
					if setup.target.is_some() || scans.len() != 1 {
						return Ok(Err(Refused::Invalid("an area's batch is one scan, following no one".to_owned())));
					}
				}
				_ => return Ok(Err(Refused::Invalid(format!("a {} batch scans {}", <&str>::from(kind), if gmb.is_some() { "no GBP" } else { "GBPs alone" })))),
			}
			let price = match setup.source {
				Source::Places => ledger::rate(&mut tx, PlacesRequest::Ids.into()).await?.price(),
				Source::MapsPack { .. } => ledger::rate(&mut tx, DataForSeoTask::MapsSerp.into()).await?.price(),
			};
			cost += price * i64::try_from(setup.searches().first)?;
		}
		let balance = ledger::renewed(&mut tx, owner, now, &self.renewal).await?;
		if balance < cost {
			return Ok(Err(Refused::Conflict(format!("the batch's first searches cost {cost} tokens and you hold {balance}: cut it to fit"))));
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
			let id = db::insert(&mut tx, *gmb, owner, setup, None, Some(b.id), now).await?;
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

	/// What a scan's search and a rival's details cost §owner§ on the rotation, and what they hold.
	pub async fn scan_prices(&self, owner: Uuid) -> eyre::Result<Prices> {
		let mut tx = self.store.begin_write().await?;
		let search = ledger::rate(&mut tx, PlacesRequest::Ids.into()).await?.price();
		let rival = ledger::rate(&mut tx, PlacesRequest::Rival.into()).await?.price();
		let serp = ledger::rate(&mut tx, DataForSeoTask::MapsSerp.into()).await?.price();
		let balance = ledger::renewed(&mut tx, owner, Timestamp::now(), &self.renewal).await?;
		tx.commit().await.wrap_err("committing a renewal")?;
		Ok(Prices { search, rival, serp, balance })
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
		let ids = ledger::rate(&mut tx, PlacesRequest::Ids.into()).await?.price();
		let rival = ledger::rate(&mut tx, PlacesRequest::Rival.into()).await?.price();
		let serp = ledger::rate(&mut tx, DataForSeoTask::MapsSerp.into()).await?;
		db::set_state(&mut tx, scan.id, State::Running, None, None).await?;
		let gmail = match scan.gmb_id {
			Some(g) => gmb_db::gmb_of(&mut tx, None, g).await?.ok_or_else(|| eyre::eyre!("rank scan {} of a GBP gone", scan.id))?.gmail_id,
			None => None,
		};
		tx.commit().await.wrap_err("committing a rank scan's run")?;
		Ok(Run {
			panel: self.clone(),
			of: scan.clone(),
			scan: scan.id,
			by: scan.by,
			gmail,
			counts: Arc::new(Counts {
				searches: AtomicI64::new(scan.searches),
				rivals: AtomicI64::new(scan.rivals),
				spent: AtomicI64::new(scan.spent),
				prices: (ids, rival),
			}),
			serp,
		})
	}
}

/// A scan being run: what it buys, and what it keeps.
pub struct Run {
	panel: Panel,
	/// As it began.
	of: Scan,
	scan: i64,
	by: Uuid,
	/// Its GBP's gmail, whose Maps key is tried first.
	gmail: Option<i64>,
	counts: Arc<Counts>,
	/// A SERP's, as it began.
	serp: Rate,
}
impl Run {
	/// `gop` bought for the scan's person, unless the queries cache holds an answer fetched since `since`.
	pub async fn buy(&self, gop: sa_places::Gop<'_>, since: Timestamp) -> Result<(), sa_places::Error> {
		let purse = Counted {
			tokens: self.panel.purse(Spender::new(self.by)),
			counts: self.counts.clone(),
		};
		let payer = self.panel.payer(self.by, self.gmail, Some(&purse)).await.map_err(|e| sa_places::Error::Purse(format!("{e:#}")))?;
		self.panel.google.asked(gop, since, &payer).await
	}

	/// A Maps SERP (DataForSEO's `url`, `body`) bought for the scan's person on the conductor's account,
	/// unless the queries cache holds one fetched since `since`; charged once it is kept.
	pub async fn serp(&self, dfs: &DataForSeo, url: &str, body: &str, since: Timestamp) -> Result<(), SerpError> {
		let cache: &dyn QueriesCache = &self.panel.store;
		let failed = |e: sa_places::Error| SerpError::Failed(eyre::eyre!(e));
		let key = Key::of(&gop(url, body));
		//LOOP: until the answer is kept, or this run holds the claim to buy it
		loop {
			match cache.claim(Scheme::Gop, key, Some(since)).await.map_err(failed)? {
				Claim::Stored(_) => return Ok(()),
				Claim::Held { .. } => tokio::time::sleep(std::time::Duration::from_millis(500)).await,
				Claim::Granted { .. } => break,
			}
		}
		let bought = self.bought_serp(dfs, url, body).await;
		let answer = match bought {
			Ok(a) => a,
			Err(e) => {
				if let Err(r) = cache.release(Scheme::Gop, key).await {
					// the buy's error is the one to tell; the claim lapses with its lease anyway
					tracing::warn!(error = %r, "releasing a SERP's claim after a failed buy");
				}
				return Err(e);
			}
		};
		let item = Item::from(DataForSeoTask::MapsSerp);
		cache
			.put(
				Scheme::Gop,
				key,
				Put {
					answer,
					request: gop(url, body),
					bought: Some(Billed { item, bill: Bill::Ours, account: None }),
				},
			)
			.await
			.map_err(failed)?;
		let price = self.serp.price();
		let entry = Entry {
			at: Timestamp::now(),
			delta: -price,
			kind: Kind::Charge,
			charged: Some(Charged {
				service: DATAFORSEO.to_owned(),
				key: key.to_string(),
				label: Some(format!("Rank scan · Maps SERP {scan}", scan = self.scan)),
			}),
			cost: Some(self.serp.cost_of(item, 1)),
			by: None,
			note: None,
		};
		let mut tx = self.panel.store.begin_write().await?;
		if price > 0 {
			ledger::append(&mut tx, self.by, &entry).await?;
		}
		self.counts.searches.fetch_add(1, Ordering::SeqCst);
		self.counts.spent.fetch_add(price, Ordering::SeqCst);
		self.counted(&mut tx).await?;
		tx.commit().await.wrap_err("committing a SERP's charge")?;
		Ok(())
	}

	/// The SERP, once the person's balance covers it and DataForSEO answered its one task.
	async fn bought_serp(&self, dfs: &DataForSeo, url: &str, body: &str) -> Result<serde_json::Value, SerpError> {
		let mut tx = self.panel.store.begin_write().await?;
		let balance = ledger::renewed(&mut tx, self.by, Timestamp::now(), &self.panel.renewal).await?;
		tx.commit().await.wrap_err("committing a renewal")?;
		let price = self.serp.price();
		if balance < price {
			return Err(SerpError::Unpaid(format!("a Maps SERP costs {price} tokens, and you hold {balance}: ask for tokens")));
		}
		let resp = dfs
			.http
			.post(dfs.at(url))
			.header(reqwest::header::AUTHORIZATION, dfs.auth.as_str())
			.header(reqwest::header::CONTENT_TYPE, "application/json")
			.body(body.to_owned())
			.send()
			.await
			.wrap_err("asking DataForSEO")?;
		let status = resp.status();
		let text = resp.text().await.wrap_err("reading DataForSEO's answer")?;
		tracing::info!(url, %status, scan = self.scan, "DataForSEO asked");
		let answer: serde_json::Value = serde_json::from_str(&text).wrap_err_with(|| format!("DataForSEO answered {status} with non-JSON: {text}"))?;
		let said = |v: &serde_json::Value| format!("{} {}", v["status_code"], v["status_message"].as_str().unwrap_or_default());
		if !status.is_success() || answer["status_code"] != 20000 {
			return Err(SerpError::Failed(eyre::eyre!("DataForSEO refused the request: {status} {}", said(&answer))));
		}
		let task = &answer["tasks"][0];
		if task["status_code"] != 20000 {
			return Err(SerpError::Refused(said(task)));
		}
		Ok(answer)
	}

	/// Cell (`term`, `point`) answered, kept with what was bought so far.
	pub async fn answered(&self, term: usize, point: usize, answer: &Answer) -> eyre::Result<()> {
		let mut tx = self.panel.store.begin_write().await?;
		db::answered(&mut tx, self.scan, term, point, answer).await?;
		self.counted(&mut tx).await?;
		tx.commit().await.wrap_err("committing a rank scan's cell")
	}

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
		let name = gmb_db::gmb_of(tx, None, s.gmb_id).await?.map(|g| g.name).ok_or_else(|| eyre::eyre!("schedule {schedule} of a GBP gone"))?;
		match state {
			State::Failed => {
				let why = why.expect("a failed scan says why");
				self.panel.tell_rank_scan_failed(tx, s.by, s.gmb_id, &name, &format!("scan:{}", self.scan), why, now).await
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

/// Why `owner` cannot scan `setup` of their GBP `gmb` now, if they cannot.
async fn startable(tx: &mut sqlx::SqliteConnection, owner: Uuid, gmb: i64, setup: &Setup) -> eyre::Result<Result<(), Refused>> {
	if let Err(e) = setup.check() {
		return Ok(Err(Refused::Invalid(e.to_string())));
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
		return Ok(Err(Refused::Invalid(format!("a scan of {} follows its place {:?}, not {:?}", g.name, g.place_id, target.place_id))));
	}
	Ok(Ok(()))
}

/// The scan's own owner's scan `id`.
async fn owned(conn: &mut sqlx::SqliteConnection, owner: Uuid, id: i64) -> eyre::Result<Option<Scan>> {
	let Some(scan) = db::scan(conn, id).await? else { return Ok(None) };
	Ok(match scan.gmb_id {
		Some(g) => gmb_db::gmb_of(conn, Some(owner), g).await?.map(|_| scan),
		None => (scan.by == owner).then_some(scan),
	})
}

/// What a run bought on the rotation, and charged, at the prices as it began.
#[derive(Debug)]
struct Counts {
	searches: AtomicI64,
	rivals: AtomicI64,
	spent: AtomicI64,
	/// A search's and a rival's.
	prices: (i64, i64),
}

/// The person's purse, each buy counted for the scan.
struct Counted {
	tokens: Tokens,
	counts: Arc<Counts>,
}
impl Purse for Counted {
	fn hold(&self, sku: PlacesRequest) -> Pending<'_, Box<dyn Hold>> {
		Box::pin(async move {
			let held = self.tokens.hold(sku).await?;
			Ok(Box::new(Count {
				held,
				sku,
				counts: self.counts.clone(),
			}) as Box<dyn Hold>)
		})
	}
}

struct Count {
	held: Box<dyn Hold>,
	sku: PlacesRequest,
	counts: Arc<Counts>,
}
impl Hold for Count {
	fn paid(self: Box<Self>, bought: Bought) -> Pending<'static, ()> {
		let c = &self.counts;
		let price = match self.sku {
			PlacesRequest::Ids => {
				c.searches.fetch_add(1, Ordering::SeqCst);
				c.prices.0
			}
			PlacesRequest::Rival => {
				c.rivals.fetch_add(1, Ordering::SeqCst);
				c.prices.1
			}
			sku => unreachable!("a scan buys its searches and its rivals alone, not {sku:?}"),
		};
		c.spent.fetch_add(price, Ordering::SeqCst);
		self.held.paid(bought)
	}
}
