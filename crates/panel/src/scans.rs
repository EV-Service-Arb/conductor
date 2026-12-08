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
use gmaps_scan_core::scan::{Answer, Setup};
use jiff::Timestamp;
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
	pub gmb_id: i64,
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
}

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
		if let Err(e) = setup.check() {
			return Ok(Err(Refused::Invalid(e.to_string())));
		}
		let Some(target) = &setup.target else {
			return Ok(Err(Refused::Invalid("a GBP's scan follows it: its setup names it as its target".to_owned())));
		};
		let mut tx = self.store.begin_write().await?;
		if !is_open(&mut tx).await? {
			return Ok(Err(Refused::Closed));
		}
		let Some(g) = gmb_db::gmb_of(&mut tx, Some(owner), gmb).await? else {
			return Ok(Err(Refused::NotFound));
		};
		match g.state {
			GbpState::Draft | GbpState::Verifying => {
				return Ok(Err(Refused::Conflict(format!("{} is not in the pack until Google verifies it", g.name))));
			}
			GbpState::Verified | GbpState::Suspended => {}
		}
		if g.place_id.as_deref() != Some(target.place_id.as_str()) {
			return Ok(Err(Refused::Invalid(format!(
				"a scan of {} follows its place {:?}, not {:?}",
				g.name, g.place_id, target.place_id
			))));
		}
		let id = db::insert(&mut tx, gmb, owner, &setup, now).await?;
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
			let g = gmb_db::gmb_of(&mut conn, None, s.gmb_id).await?.ok_or_else(|| eyre::eyre!("rank scan {} of a GBP gone", s.id))?;
			out.push((s, g.name));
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
		let gmail = gmb_db::gmb_of(&mut tx, None, scan.gmb_id)
			.await?
			.ok_or_else(|| eyre::eyre!("rank scan {} of a GBP gone", scan.id))?
			.gmail_id;
		tx.commit().await.wrap_err("committing a rank scan's run")?;
		Ok(Run {
			panel: self.clone(),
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
		tx.commit().await.wrap_err("committing a rank scan's end")?;
		self.panel.scans.stopping.lock().expect("never poisoned: no panic while held").remove(&self.scan);
		Ok(())
	}

	async fn counted(&self, tx: &mut sqlx::SqliteConnection) -> eyre::Result<()> {
		let c = &self.counts;
		db::bought(tx, self.scan, c.searches.load(Ordering::SeqCst), c.rivals.load(Ordering::SeqCst), c.spent.load(Ordering::SeqCst)).await
	}
}

/// The scan's own owner's scan `id`.
async fn owned(conn: &mut sqlx::SqliteConnection, owner: Uuid, id: i64) -> eyre::Result<Option<Scan>> {
	let Some(scan) = db::scan(conn, id).await? else { return Ok(None) };
	Ok(gmb_db::gmb_of(conn, Some(owner), scan.gmb_id).await?.map(|_| scan))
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
