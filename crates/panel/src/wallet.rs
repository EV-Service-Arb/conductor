//! A person's money for what SA sells (docs/spec/wallet.md): their house credits here, spent first, then
//! what they moved to their SA account on banking. Their main balance is never SA's to draw on.
//!
//! ```text
//! room(wallet): banking read (the SA account, the mandate's caps), before any write
//!   ─ the spend's write: credits renewed, the debits banking may not count yet taken off its read
//!     ─ at a buy: refused past reach, nothing written; after the fact: cut at reach, the rest the house's
//!     ─ credits first into the ledger, the rest a debit beside its row
//!   ─ committed: each debit sent as banking's Charge under its id until answered
//! ```

use std::{
	collections::HashMap,
	future::Future,
	pin::Pin,
	sync::{Arc, Mutex},
};

use eyre::WrapErr;
use jiff::{SignedDuration, Timestamp};
use sa_core::{
	prices::{Unpaid, Usd},
	tokens::Renewal,
};
use sa_wire::prices::{Item, Start, Wallet};
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;
use uuid::Uuid;

pub use crate::store::tokens::Charged as Label;
use crate::{
	Panel,
	store::{
		tokens::{self as ledger, Entry, Kind, Owed},
		wallet as db,
	},
};

pub type Pending<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Banking's scope ledger, as SA's client of it.
pub trait Bank: std::fmt::Debug + Send + Sync {
	/// `subject`'s money as a charge would see it now; `None`: no live mandate of theirs for SA.
	fn balance<'a>(&'a self, subject: &'a str) -> Pending<'a, Result<Option<Balance>, BankError>>;
	fn charge<'a>(&'a self, debit: &'a Debit) -> Pending<'a, Result<Charged, BankError>>;
	/// `debit`, charged as `charge_id`, given back whole: what it spilled to their main, the rest to SA's
	/// compartment. Its payout's id there.
	fn refund<'a>(&'a self, debit: &'a Debit, charge_id: &'a str) -> Pending<'a, Result<String, BankError>>;
	/// Where a person grants SA the mandate its charges stand on.
	fn mandate_url(&self) -> Pending<'_, Result<String, BankError>>;
	/// A token's worth, in millionths of a dollar, as SA's unit.
	fn publish_unit(&self, usd_micros: i64) -> Pending<'_, eyre::Result<()>>;
}

#[derive(Debug, thiserror::Error)]
pub enum BankError {
	/// Banking's reason. It kept nothing: the same ask under the same key is a new one.
	#[error("banking refused: {0}")]
	Refused(String),
	/// Not answered: asked again later.
	#[error("banking did not answer: {0:#}")]
	Unavailable(eyre::Report),
}

/// Why banking refuses a charge until its person or banking changes something: what they spent stays owed. Any
/// other reason refuses it for good.
const OWED: [&str; 5] = ["insufficient_funds", "mandate_required", "mandate_cap", "user_frozen", "scope_frozen"];

/// How long a refused debit or refund waits before it is sent again, doubled at each refusal up to [`LONGEST_WAIT`].
const FIRST_WAIT: SignedDuration = SignedDuration::from_secs(30);
const LONGEST_WAIT: SignedDuration = SignedDuration::from_mins(10);

/// Debits, or refunds, banking refused and will be asked again, by debit. In memory alone: a restart asks each at once.
#[derive(Debug, Default)]
pub(crate) struct Refusals(Mutex<HashMap<Uuid, Refusal>>);

#[derive(Debug)]
struct Refusal {
	user: Uuid,
	usd_micros: i64,
	wait: SignedDuration,
	due: Timestamp,
}

impl Refusals {
	fn held(&self) -> std::sync::MutexGuard<'_, HashMap<Uuid, Refusal>> {
		self.0.lock().expect("never poisoned: no panic while held")
	}

	fn waits(&self, debit: Uuid, now: Timestamp) -> bool {
		self.held().get(&debit).is_some_and(|r| now < r.due)
	}

	/// `d` refused at `now`; whether for the first time.
	fn refused(&self, d: &Debit, now: Timestamp) -> bool {
		let mut held = self.held();
		let before = held.get(&d.id).map(|r| r.wait);
		let wait = before.map_or(FIRST_WAIT, |w| (w * 2).min(LONGEST_WAIT));
		let refusal = Refusal {
			user: d.user,
			usd_micros: d.usd_micros,
			wait,
			due: now + wait,
		};
		held.insert(d.id, refusal);
		before.is_none()
	}

	fn settled(&self, debit: Uuid) {
		self.held().remove(&debit);
	}

	/// What `user` owes of them.
	fn of(&self, user: Uuid) -> i64 {
		self.held().values().filter(|r| r.user == user).map(|r| r.usd_micros).sum()
	}
}

/// A person's wallet as banking reads it for SA, in millionths of a dollar.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Balance {
	/// Allocated to SA, less what is held and recorded unposted.
	pub available: i64,
	pub cap_per_op: i64,
	/// The mandate's 24 h cap less what it counted in the last 24 h.
	pub left_24h: i64,
}

/// What a spend asks banking to charge.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Debit {
	/// Its key there: `debit:<id>`.
	pub id: Uuid,
	pub user: Uuid,
	pub subject: String,
	pub usd_micros: i64,
	/// Its person started it: kept for the record, the same money pays either way.
	pub by_person: bool,
	pub memo: String,
}

/// Banking's answer to a debit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Charged {
	pub charge_id: String,
	/// Taken from their main: 0 but for a debit charged before SA stopped drawing on it.
	pub spilled: i64,
}

/// A person's wallet as banking read it.
#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Banked {
	/// This conductor has no bank: credits alone.
	None,
	/// No live mandate of theirs, or concierge has not told their key on banking yet.
	Unlinked,
	Down(String),
	Linked(Balance),
}

/// What a room reaches in a write.
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
pub struct Reach {
	pub(crate) credits: i64,
	/// What banking would charge.
	bank: i64,
	/// The most the mandate's caps let one charge take now, whatever the SA account holds.
	cap: i64,
	/// Named to a replica from before `cap`, which reads no answer without it; always 0, and no part of the API.
	#[schemars(skip)]
	unreached: i64,
}
// by hand: a default on `cap` would make it optional in the API
impl<'de> Deserialize<'de> for Reach {
	fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
		#[derive(Deserialize)]
		struct Read {
			credits: i64,
			bank: i64,
			cap: Option<i64>,
		}
		let Read { credits, bank, cap } = Read::deserialize(d)?;
		// an upstream from before `cap` names none: its SA account is then what lacks
		Ok(Self::new(credits, bank, cap.unwrap_or(i64::MAX)))
	}
}
impl Reach {
	//@codestyle::skip(swappable-args)
	fn new(credits: i64, bank: i64, cap: i64) -> Self {
		Self { credits, bank, cap, unreached: 0 }
	}

	pub(crate) fn total(&self) -> i64 {
		self.credits + self.bank
	}
}

/// How a replica's spend is taken upstream.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum How {
	Reach,
	Whole,
	UpTo,
	Back,
}

/// A spend a replica asks upstream to take from its subject (docs/ARCHITECTURE.md, Profile replica).
#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ReplicaSpend")]
pub struct Asked {
	/// Who started it on the replica.
	pub start: Start,
	pub how: How,
	/// Units of each item, priced at upstream's rates; one tool's items.
	pub of: Vec<(Item, i64)>,
	pub unshared: bool,
	/// Its charge's key and label in the ledger.
	pub key: String,
	pub label: Option<String>,
}

/// Upstream's answer to a replica's spend: what its way returns, what reaches after it.
#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ReplicaSpent")]
pub struct Taken {
	pub value: i64,
	pub reach: Reach,
	pub bank: Banked,
}

/// What a wallet may spend, read off banking before the write that spends it.
pub(crate) struct Room {
	pub(crate) wallet: Wallet,
	read_at: Timestamp,
	pub(crate) bank: Banked,
	/// What banking refused of what they spent before: still owed, and taken off what reaches.
	pub(crate) owed: i64,
	/// A replica's: every spend priced and taken upstream, what reaches as it last answered.
	upstream: Option<(Arc<crate::replica::Upstream>, Mutex<Reach>)>,
}
impl Room {
	/// Credits renewed up to `now`, and what banking would charge: its read less the debits it may not count.
	pub(crate) async fn reach(&self, tx: &mut SqliteConnection, renewal: &Renewal, now: Timestamp) -> eyre::Result<Reach> {
		if let Some((_, reach)) = &self.upstream {
			return Ok(reach.lock().expect("never poisoned: no panic while held").clone());
		}
		let credits = ledger::renewed(tx, self.wallet.user, now, renewal).await?;
		assert!(credits >= 0, "credits are never spent past 0: {} holds {credits}", self.wallet.user);
		let Banked::Linked(b) = &self.bank else {
			return Ok(Reach::new(credits, 0, 0));
		};
		let uncounted = db::uncounted(tx, self.wallet.user, self.read_at).await?;
		// r[impl wallet.own-account]
		let cap = (b.left_24h - uncounted).min(b.cap_per_op).max(0);
		let bank = (b.available - uncounted).min(cap).max(0);
		Ok(Reach::new(credits, bank, cap))
	}

	/// `spend` taken upstream `how`, upstream's price: what the way returns; `None` on no replica.
	async fn upstream(&self, how: How, spend: &Spend) -> eyre::Result<Option<Result<i64, Short>>> {
		let Some((link, reach)) = &self.upstream else { return Ok(None) };
		eyre::ensure!(!spend.of.is_empty(), "a replica's spend names what it is for: {}", spend.label.key);
		let asked = Asked {
			start: self.wallet.start,
			how,
			of: spend.of.clone(),
			unshared: spend.unshared,
			key: spend.label.key.clone(),
			label: spend.label.label.clone(),
		};
		Ok(Some(match link.spend(&asked).await? {
			Ok(taken) => {
				*reach.lock().expect("never poisoned: no panic while held") = taken.reach;
				Ok(taken.value)
			}
			Err(unpaid) => Err(Short {
				need: 0,
				credits: 0,
				owed: 0,
				why: Lack::Upstream(unpaid),
			}),
		}))
	}

	/// `price` spent whole, or refused with nothing written.
	pub(crate) async fn spend(&self, tx: &mut SqliteConnection, renewal: &Renewal, price: i64, spend: Spend) -> eyre::Result<Result<i64, Short>> {
		if let Some(taken) = self.upstream(How::Whole, &spend).await? {
			return Ok(taken);
		}
		let reach = self.reach(tx, renewal, spend.at).await?;
		if reach.total() < price {
			return Ok(Err(self.short(&reach, price)));
		}
		self.take(tx, &reach, price, spend, false).await.map(Ok)
	}

	/// What is spent after the fact: as much of `price` as reaches, the rest the house's. What was charged.
	pub(crate) async fn spend_up_to(&self, tx: &mut SqliteConnection, renewal: &Renewal, price: i64, spend: Spend) -> eyre::Result<i64> {
		if let Some(taken) = self.upstream(How::UpTo, &spend).await? {
			return taken.map_err(|short| eyre::eyre!("upstream refused a spend after the fact: {short}"));
		}
		let reach = self.reach(tx, renewal, spend.at).await?;
		let charged = price.min(reach.total());
		self.take(tx, &reach, charged, spend, false).await?;
		Ok(charged)
	}

	/// What failed to deliver, spent as [`Self::spend_up_to`] and owed back whole: its credits as a kick-back, its
	/// debit refunded by banking once charged. What of it was credits.
	pub(crate) async fn kick_back(&self, tx: &mut SqliteConnection, renewal: &Renewal, price: i64, spend: Spend) -> eyre::Result<i64> {
		if let Some(taken) = self.upstream(How::Back, &spend).await? {
			return taken.map_err(|short| eyre::eyre!("upstream refused a spend owed back: {short}"));
		}
		let reach = self.reach(tx, renewal, spend.at).await?;
		let charged = price.min(reach.total());
		self.take(tx, &reach, charged, spend, true).await?;
		Ok(charged.min(reach.credits))
	}

	/// Why `need` is past `reach`.
	pub(crate) fn short(&self, reach: &Reach, need: i64) -> Short {
		let why = match &self.bank {
			Banked::None | Banked::Unlinked => Lack::Unlinked,
			Banked::Down(e) => Lack::Down(e.clone()),
			Banked::Linked(_) if need - reach.credits > reach.cap => Lack::Capped(reach.cap),
			Banked::Linked(_) => Lack::SaBalance(reach.bank),
		};
		Short {
			need,
			credits: reach.credits,
			owed: self.owed,
			why,
		}
	}

	/// `price` within `reach`, credits first, owed back whole when `back`: what was left within it.
	async fn take(&self, tx: &mut SqliteConnection, reach: &Reach, price: i64, spend: Spend, back: bool) -> eyre::Result<i64> {
		assert!(price <= reach.total(), "{price} taken past reach {}", reach.total());
		if price == 0 {
			return Ok(reach.total());
		}
		let credits = price.min(reach.credits);
		let memo: String = spend.label.label.as_deref().unwrap_or(&spend.label.key).chars().take(140).collect();
		if back && credits > 0 {
			ledger::owe(tx, self.wallet.user, spend.at, credits, &Owed::Charge(spend.label.clone())).await?;
		}
		let entry = Entry {
			at: spend.at,
			delta: -credits,
			kind: Kind::Charge,
			charged: Some(spend.label),
			cost: spend.cost,
			by: None,
			note: None,
		};
		let ledger_id = ledger::append(tx, self.wallet.user, &entry).await?;
		if price > credits {
			let debit = db::New {
				user: self.wallet.user,
				ledger_id,
				usd_micros: price - credits,
				by_person: self.wallet.start == Start::Person,
				memo: &memo,
				at: spend.at,
				refund: back,
			};
			db::debit(tx, &debit).await?;
		}
		Ok(reach.total() - price)
	}
}

/// Why a spend is refused.
#[derive(Debug)]
pub(crate) struct Short {
	need: i64,
	credits: i64,
	owed: i64,
	why: Lack,
}

#[derive(Debug)]
enum Lack {
	Unlinked,
	Down(String),
	/// Past what the mandate's caps let a charge take now, this much: no money moved helps.
	Capped(i64),
	/// Their SA account holds this much.
	SaBalance(i64),
	/// Upstream's refusal, as it said it.
	Upstream(Unpaid),
}

impl Short {
	/// The refusal, `say` its words.
	pub(crate) fn told(&self, say: impl FnOnce(&Self) -> String) -> Unpaid {
		Unpaid {
			why: say(self),
			sa_balance: match &self.why {
				Lack::SaBalance(_) => true,
				Lack::Upstream(unpaid) => unpaid.sa_balance,
				Lack::Unlinked | Lack::Down(_) | Lack::Capped(_) => false,
			},
		}
	}
}

impl std::fmt::Display for Short {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		let Self { need, credits, owed, why } = self;
		let (need, credits) = (Usd(*need), Usd(*credits));
		match why {
			Lack::Unlinked => write!(f, "it costs {need}, past your {credits} of credits: let SA charge your wallet")?,
			Lack::Down(e) => write!(f, "it costs {need}, past your {credits} of credits, and your wallet does not answer now: {e}")?,
			Lack::Capped(cap) => write!(f, "it costs {need}, past your {credits} of credits and the {} you let SA charge now", Usd(*cap))?,
			Lack::SaBalance(held) => write!(f, "it costs {need}, past your {credits} of credits and {} on your SA account: move money to it", Usd(*held))?,
			Lack::Upstream(unpaid) => write!(f, "{unpaid}")?,
		}
		f.write_str(&owing(*owed))
	}
}

/// What a refusal adds for one who owes `owed`: why their SA account reaches less than it holds.
pub(crate) fn owing(owed: i64) -> String {
	match owed {
		0 => String::new(),
		owed => format!("; {} you spent before is still unpaid and is taken first", Usd(owed)),
	}
}

/// A charge as the ledger names it.
pub(crate) struct Spend {
	pub(crate) at: Timestamp,
	pub(crate) label: Label,
	/// What it cost us; `None`, an item had no cost.
	pub(crate) cost: Option<i64>,
	/// What it is for, in units of each item: what upstream prices a replica's by.
	pub(crate) of: Vec<(Item, i64)>,
	/// Priced at [`sa_core::prices::UNSHARED_PREMIUM`]: a study's lattice nobody else shares.
	pub(crate) unshared: bool,
}

impl Panel {
	/// A token's worth now, in millionths of a dollar, and every rate it was set at, newest first.
	pub async fn token_rates(&self) -> eyre::Result<Vec<(i64, String, Timestamp)>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a token's rates")?;
		db::rates(&mut conn).await
	}

	/// An admin (`by`, their email) sets what a token is worth: banking told first, as SA's unit.
	pub async fn set_token_rate(&self, usd_micros: i64, by: &str, now: Timestamp) -> eyre::Result<Result<(), crate::Refused>> {
		if usd_micros <= 0 {
			return Ok(Err(crate::Refused::Invalid(format!("a token is worth more than nothing: {usd_micros} µ$"))));
		}
		if let Some(bank) = &self.bank
			&& let Err(e) = bank.publish_unit(usd_micros).await
		{
			return Ok(Err(crate::Refused::Unavailable(format!("banking was not told the rate, so it is not set: {e:#}"))));
		}
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a token's rate")?;
		db::set_rate(&mut conn, usd_micros, by, now).await?;
		tracing::info!(by, usd_micros, "a token's worth set");
		Ok(Ok(()))
	}

	/// Banking told what a token is worth now: once at boot, so it holds the rate whatever was lost before.
	pub async fn publish_unit(&self) -> eyre::Result<()> {
		let Some(bank) = &self.bank else { return Ok(()) };
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a token's rate")?;
		bank.publish_unit(db::rate(&mut conn).await?).await
	}

	/// Where a person grants SA the mandate its charges stand on.
	pub async fn mandate_url(&self) -> eyre::Result<Result<String, crate::Refused>> {
		let Some(bank) = &self.bank else {
			return Ok(Err(crate::Refused::Unavailable("this conductor charges no wallet".to_owned())));
		};
		match bank.mandate_url().await {
			Ok(url) => Ok(Ok(url)),
			Err(BankError::Unavailable(e)) => Ok(Err(crate::Refused::Unavailable(format!("banking does not answer: {e:#}")))),
			Err(e @ BankError::Refused(_)) => Err(eyre::eyre!(e).wrap_err("asking for a mandate")),
		}
	}

	/// What `wallet` may spend now, read before the write that spends it.
	pub(crate) async fn room(&self, wallet: Wallet) -> eyre::Result<Room> {
		let read_at = Timestamp::now();
		if let Some(link) = &self.upstream {
			let reach = Asked {
				start: wallet.start,
				how: How::Reach,
				of: vec![],
				unshared: false,
				key: String::new(),
				label: None,
			};
			let taken = link.spend(&reach).await?.map_err(|why| eyre::eyre!("upstream refused to read a reach: {why}"))?;
			return Ok(Room {
				wallet,
				read_at,
				bank: taken.bank,
				owed: 0, // upstream's refusals say it
				upstream: Some((link.clone(), Mutex::new(taken.reach))),
			});
		}
		let bank = match &self.bank {
			None => Banked::None,
			Some(bank) => {
				let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a person's key on banking")?;
				match db::subject(&mut conn, wallet.user).await? {
					None => Banked::Unlinked,
					Some(subject) => match bank.balance(&subject).await {
						Ok(Some(b)) => Banked::Linked(b),
						Ok(None) => Banked::Unlinked,
						Err(BankError::Unavailable(e)) => {
							tracing::warn!(user_id = %wallet.user, error = format!("{e:#}"), "banking unread: credits alone reach");
							Banked::Down(format!("{e:#}"))
						}
						Err(e @ BankError::Refused(_)) => return Err(eyre::eyre!(e).wrap_err(format!("reading {}'s wallet", wallet.user))),
					},
				}
			}
		};
		Ok(Room {
			wallet,
			read_at,
			bank,
			owed: self.debits_refused.of(wallet.user),
			upstream: None,
		})
	}

	/// A replica's spend for `user` (`subject`'s grant), priced here and taken as `asked.how`: refused only whole.
	pub async fn replica_spend(&self, user: Uuid, asked: Asked, now: Timestamp) -> eyre::Result<Result<Taken, crate::Refused>> {
		let room = self.room(Wallet { user, start: asked.start }).await?;
		let mut tx = self.store.begin_write().await?;
		if !crate::tokens::is_open(&mut tx).await? {
			return Ok(Err(crate::Refused::Closed));
		}
		let per = asked.of.first().map_or(1, |(i, _)| i.per());
		let (mut owed, mut cost) = (0, 0);
		for &(item, units) in &asked.of {
			if item.per() != per || item.tool() != asked.of[0].0.tool() || units < 0 {
				return Ok(Err(crate::Refused::Invalid(format!("{units} of {item}: one tool's items, 0 or more of each"))));
			}
			let rate = ledger::rate(&mut tx, item).await?;
			let price = if asked.unshared { crate::placement::unshared(rate.price()) } else { rate.price() };
			owed += price * units;
			cost += rate.cost_of(item, units);
		}
		let price = (owed + per - 1).div_euclid(per);
		let spend = Spend {
			at: now,
			label: Label {
				service: asked.of.first().map_or("", |(i, _)| i.tool()).to_owned(),
				key: asked.key,
				label: asked.label,
			},
			cost: Some(cost),
			of: asked.of,
			unshared: asked.unshared,
		};
		let value = match asked.how {
			How::Reach => 0,
			How::Whole => match room.spend(&mut tx, &self.renewal, price, spend).await? {
				Ok(left) => left,
				Err(short) => return Ok(Err(crate::Refused::Unaffordable(short.told(ToString::to_string)))),
			},
			How::UpTo => room.spend_up_to(&mut tx, &self.renewal, price, spend).await?,
			How::Back => room.kick_back(&mut tx, &self.renewal, price, spend).await?,
		};
		let reach = room.reach(&mut tx, &self.renewal, now).await?;
		tx.commit().await.wrap_err("committing a replica's spend")?;
		if asked.how != How::Reach && price > 0 {
			self.spent();
		}
		Ok(Ok(Taken { value, reach, bank: room.bank }))
	}

	/// A spend was written: banking and review_archive are told.
	pub(crate) fn spent(&self) {
		self.debits_due.notify_one();
		self.snapshot_due.notify_one();
	}

	/// Until a spend asks banking to charge.
	pub async fn debits_due(&self) {
		self.debits_due.notified().await;
	}

	/// Every debit banking has not answered and whose wait is over at `now`, sent. One banking does not answer waits
	/// for the next call. One it refuses for now stays owed: off its person's reach, and sent again under its key.
	// r[impl wallet.owed]
	pub async fn send_debits(&self, now: Timestamp) -> eyre::Result<()> {
		let unanswered = {
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection for debits to send")?;
			db::unanswered(&mut conn).await?
		};
		if unanswered.is_empty() {
			return Ok(());
		}
		let bank = self.bank.as_ref().expect("a debit is written only past a bank's read");
		for (d, back) in unanswered {
			if self.debits_refused.waits(d.id, now) {
				continue;
			}
			let answer = match bank.charge(&d).await {
				Ok(c) => Ok(c),
				// owed back whole, so nothing of it is owed: a charge later would only be refunded
				Err(BankError::Refused(why)) if !back && OWED.contains(&why.as_str()) => {
					let (debit, user_id, usd_micros) = (d.id, d.user, d.usd_micros);
					match self.debits_refused.refused(&d, now) {
						true => tracing::error!(%debit, %user_id, usd_micros, why, "banking refused a debit: owed, and sent again"),
						false => tracing::warn!(%debit, %user_id, usd_micros, why, "banking refused a debit again: still owed"),
					}
					continue;
				}
				Err(BankError::Refused(why)) => {
					tracing::error!(debit = %d.id, user_id = %d.user, usd_micros = d.usd_micros, why, "banking refused a debit: the house's loss");
					Err(why)
				}
				Err(BankError::Unavailable(e)) => {
					tracing::warn!(debit = %d.id, error = format!("{e:#}"), "banking unanswered: the debit is sent again");
					return Ok(());
				}
			};
			let now = Timestamp::now(); // when banking answered: a balance read before it may not count it
			let mut tx = self.store.begin_write().await?;
			db::answered(&mut tx, d.id, answer.as_ref().map_err(String::as_str), now).await?;
			// a debit charged before SA stopped drawing on main, its answer lost then
			if let Ok(c) = &answer
				&& c.spilled > 0
			{
				self.tell_spilled(&mut tx, d.user, d.id, c.spilled, now).await?;
			}
			tx.commit().await.wrap_err("committing banking's answer to a debit")?;
			self.debits_refused.settled(d.id);
		}
		Ok(())
	}

	/// Every debit owed back that banking charged and has not refunded, refunded, each whose wait is over at `now`.
	/// One banking does not answer waits for the next call; one it refuses holds back no other.
	pub async fn send_refunds(&self, now: Timestamp) -> eyre::Result<()> {
		let unrefunded = {
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection for refunds to send")?;
			db::unrefunded(&mut conn).await?
		};
		let Some(bank) = self.bank.as_ref() else {
			eyre::ensure!(unrefunded.is_empty(), "debits to refund, and no bank to refund them");
			return Ok(());
		};
		for (d, charge_id) in unrefunded {
			if self.refunds_refused.waits(d.id, now) {
				continue;
			}
			let payout_id = match bank.refund(&d, &charge_id).await {
				Ok(id) => id,
				Err(BankError::Unavailable(e)) => {
					tracing::warn!(debit = %d.id, error = format!("{e:#}"), "banking unanswered: the refund is sent again");
					return Ok(());
				}
				Err(BankError::Refused(why)) => {
					let (debit, user_id, usd_micros) = (d.id, d.user, d.usd_micros);
					match self.refunds_refused.refused(&d, now) {
						true => tracing::error!(%debit, %user_id, usd_micros, why, "banking refused to refund a debit it charged: asked again"),
						false => tracing::warn!(%debit, %user_id, usd_micros, why, "banking refused to refund a debit again"),
					}
					continue;
				}
			};
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a refund's answer")?;
			db::refunded(&mut conn, d.id, &payout_id, Timestamp::now()).await?;
			self.refunds_refused.settled(d.id);
		}
		Ok(())
	}
}

#[cfg(test)]
mod tests {
	use serde_json::json;

	use super::Reach;

	#[test]
	fn a_reach_reads_between_replicas_from_before_its_cap_and_after() {
		let ours = serde_json::to_value(Reach::new(1, 2, 3)).unwrap();
		assert_eq!(ours, json!({ "credits": 1, "bank": 2, "cap": 3, "unreached": 0 }), "an older replica requires `unreached`");
		let read: Reach = serde_json::from_value(ours).unwrap();
		assert_eq!((read.credits, read.bank, read.cap), (1, 2, 3));
		let read: Reach = serde_json::from_value(json!({ "credits": 1, "bank": 2, "unreached": 9 })).unwrap();
		assert_eq!((read.total(), read.cap), (3, i64::MAX), "an older upstream names no cap");
	}
}
