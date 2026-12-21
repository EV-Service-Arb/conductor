//! A person's money for what SA sells (docs/spec/wallet.md): their house credits here, spent first, then
//! what they allocated to SA in their wallet on banking, and — only past it, only for an action they
//! started themselves — their wallet's main balance.
//!
//! ```text
//! room(wallet): banking read (allocation, main, the mandate's caps), before any write
//!   ─ the spend's write: credits renewed, the debits banking may not count yet taken off its read
//!     ─ at a buy: refused past reach, nothing written; after the fact: cut at reach, the rest the house's
//!     ─ credits first into the ledger, the rest a debit beside its row
//!   ─ committed: each debit sent as banking's Charge under its id until answered; a spill told to its person
//! ```

use std::{future::Future, pin::Pin};

use eyre::WrapErr;
use jiff::Timestamp;
use sa_core::{prices::Usd, tokens::Renewal};
use sa_wire::prices::{Start, Wallet};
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
	/// Banking's reason, for good: the same ask is refused again.
	#[error("banking refused: {0}")]
	Refused(String),
	/// Not answered: asked again later.
	#[error("banking did not answer: {0:#}")]
	Unavailable(eyre::Report),
}

/// A person's wallet as banking reads it for SA, in millionths of a dollar.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Balance {
	/// Allocated to SA, less what is held and recorded unposted.
	pub available: i64,
	/// What a spill could take from their main; `None`: their mandate does not let one.
	pub main: Option<i64>,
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
	// r[impl wallet.automated]
	pub by_person: bool,
	pub memo: String,
}

/// Banking's answer to a debit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Charged {
	pub charge_id: String,
	/// Taken from their main past the allocation.
	pub spilled: i64,
}

/// A person's wallet as banking read it.
#[derive(Clone, Debug)]
pub enum Banked {
	/// This conductor has no bank: credits alone.
	None,
	/// No live mandate of theirs, or concierge has not told their key on banking yet.
	Unlinked,
	Down(String),
	Linked(Balance),
}

/// What a wallet may spend, read off banking before the write that spends it.
pub(crate) struct Room {
	pub(crate) wallet: Wallet,
	read_at: Timestamp,
	pub(crate) bank: Banked,
}
impl Room {
	/// Credits renewed up to `now`, and what banking would charge: its read less the debits it may not count.
	pub(crate) async fn reach(&self, tx: &mut SqliteConnection, renewal: &Renewal, now: Timestamp) -> eyre::Result<Reach> {
		let credits = ledger::renewed(tx, self.wallet.user, now, renewal).await?;
		assert!(credits >= 0, "credits are never spent past 0: {} holds {credits}", self.wallet.user);
		let Banked::Linked(b) = &self.bank else {
			return Ok(Reach { credits, bank: 0, unreached: 0 });
		};
		let uncounted = db::uncounted(tx, self.wallet.user, self.read_at).await?;
		let main = b.main.map_or(0, |m| m.max(0)); // none: the mandate lets no spill
		// r[impl wallet.automated]
		let (reached, unreached) = match self.wallet.start {
			Start::Person => (main, 0),
			Start::Automation => (0, main),
		};
		let bank = ((b.available + reached).min(b.left_24h) - uncounted).min(b.cap_per_op).max(0);
		Ok(Reach { credits, bank, unreached })
	}

	/// `price` spent whole, or refused with nothing written.
	pub(crate) async fn spend(&self, tx: &mut SqliteConnection, renewal: &Renewal, price: i64, spend: Spend) -> eyre::Result<Result<i64, Short>> {
		let reach = self.reach(tx, renewal, spend.at).await?;
		if reach.total() < price {
			return Ok(Err(self.short(&reach, price)));
		}
		self.take(tx, &reach, price, spend, false).await.map(Ok)
	}

	/// What is spent after the fact: as much of `price` as reaches, the rest the house's. What was charged.
	pub(crate) async fn spend_up_to(&self, tx: &mut SqliteConnection, renewal: &Renewal, price: i64, spend: Spend) -> eyre::Result<i64> {
		let reach = self.reach(tx, renewal, spend.at).await?;
		let charged = price.min(reach.total());
		self.take(tx, &reach, charged, spend, false).await?;
		Ok(charged)
	}

	/// What failed to deliver, spent as [`Self::spend_up_to`] and owed back whole: its credits as a kick-back, its
	/// debit refunded by banking once charged. What of it was credits.
	pub(crate) async fn kick_back(&self, tx: &mut SqliteConnection, renewal: &Renewal, price: i64, spend: Spend) -> eyre::Result<i64> {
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
			Banked::Linked(_) => Lack::Under {
				bank: reach.bank,
				unreached: reach.unreached,
			},
		};
		Short { need, credits: reach.credits, why }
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
				// r[impl wallet.automated]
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

/// What a room reaches in a write.
pub(crate) struct Reach {
	pub(crate) credits: i64,
	/// What banking would charge.
	bank: i64,
	/// Their main, past what an action they did not start reaches.
	unreached: i64,
}

impl Reach {
	pub(crate) fn total(&self) -> i64 {
		self.credits + self.bank
	}
}

/// Why a spend is refused.
#[derive(Debug)]
pub(crate) struct Short {
	need: i64,
	credits: i64,
	why: Lack,
}

#[derive(Debug)]
enum Lack {
	Unlinked,
	Down(String),
	/// Banking reaches this much.
	Under {
		bank: i64,
		unreached: i64,
	},
}

impl std::fmt::Display for Short {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		let Self { need, credits, why } = self;
		let (need, credits) = (Usd(*need), Usd(*credits));
		match why {
			Lack::Unlinked => write!(f, "it costs {need}, past your {credits} of credits: let SA charge your wallet"),
			Lack::Down(e) => write!(f, "it costs {need}, past your {credits} of credits, and your wallet does not answer now: {e}"),
			Lack::Under { bank, unreached: 0 } => write!(f, "it costs {need}: {credits} of credits and {} allocated to SA reach, so allocate more", Usd(*bank)),
			Lack::Under { bank, .. } => write!(
				f,
				"it costs {need}: {credits} of credits and {} allocated to SA reach, and what runs without you spends no more than is allocated",
				Usd(*bank)
			),
		}
	}
}

/// A charge as the ledger names it.
pub(crate) struct Spend {
	pub(crate) at: Timestamp,
	pub(crate) label: Label,
	/// What it cost us; `None`, an item had no cost.
	pub(crate) cost: Option<i64>,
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
		Ok(Room { wallet, read_at, bank })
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

	/// Every debit banking has not answered, sent; an answered one's spill told to its person. One
	/// banking does not answer waits for the next call.
	pub async fn send_debits(&self) -> eyre::Result<()> {
		let unanswered = {
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection for debits to send")?;
			db::unanswered(&mut conn).await?
		};
		if unanswered.is_empty() {
			return Ok(());
		}
		let bank = self.bank.as_ref().expect("a debit is written only past a bank's read");
		for d in unanswered {
			let answer = match bank.charge(&d).await {
				Ok(c) => Ok(c),
				Err(BankError::Refused(why)) => {
					tracing::error!(debit = %d.id, user_id = %d.user, usd_micros = d.usd_micros, why, "banking refused a debit: the house's loss");
					Err(why)
				}
				Err(BankError::Unavailable(e)) => {
					tracing::warn!(debit = %d.id, error = format!("{e:#}"), "banking unanswered: the debit is sent again");
					return Ok(());
				}
			};
			let now = Timestamp::now();
			let mut tx = self.store.begin_write().await?;
			db::answered(&mut tx, d.id, answer.as_ref().map_err(String::as_str), now).await?;
			if let Ok(c) = &answer
				&& c.spilled > 0
			{
				self.tell_spilled(&mut tx, d.user, d.id, c.spilled, now).await?;
			}
			tx.commit().await.wrap_err("committing banking's answer to a debit")?;
		}
		Ok(())
	}

	/// Every debit owed back that banking charged and has not refunded, refunded. One banking does not answer
	/// waits for the next call.
	pub async fn send_refunds(&self) -> eyre::Result<()> {
		let unrefunded = {
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection for refunds to send")?;
			db::unrefunded(&mut conn).await?
		};
		let Some(bank) = self.bank.as_ref() else {
			eyre::ensure!(unrefunded.is_empty(), "debits to refund, and no bank to refund them");
			return Ok(());
		};
		for (d, charge_id) in unrefunded {
			let payout_id = match bank.refund(&d, &charge_id).await {
				Ok(id) => id,
				Err(BankError::Unavailable(e)) => {
					tracing::warn!(debit = %d.id, error = format!("{e:#}"), "banking unanswered: the refund is sent again");
					return Ok(());
				}
				Err(e @ BankError::Refused(_)) => return Err(eyre::eyre!(e).wrap_err(format!("refunding debit {} it charged", d.id))),
			};
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a refund's answer")?;
			db::refunded(&mut conn, d.id, &payout_id, Timestamp::now()).await?;
		}
		Ok(())
	}
}
