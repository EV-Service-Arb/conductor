//! People's house credits — a ledger whose rows are only ever added, renewed a day's worth at a time
//! whenever it is read ([`sa_core::tokens`]) — and what review_archive charges against them and their
//! wallets ([`crate::wallet`]).
//!
//! ```text
//! review_archive GET /api/conductor/charges?after=<cursor> ─ a page ─ one write: payers renewed,
//!   each charge split over them within their reach, kick-backs owed, the cursor moved
//! every change, every page, every 60 s ─ snapshot (GMBs, reaches, the cursor) ─ PUT /api/conductor/gmbs
//! ```
//!
//! **A charge is in the ledger before the cursor passes it**, and the page is taken only from
//! where the cursor stands, so a page pulled twice — a crash before its commit, a replica behind —
//! charges once. Until the import from review_archive ([`crate::import`]) opens the cursor, tokens
//! and GMBs are closed: every balance read writes a renewal, which would make the import refuse.

use std::collections::{BTreeMap, BTreeSet};

use eyre::WrapErr;
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use sa_core::{
	prices::Rate,
	tokens::{Renewal, split},
};
use sa_wire::{
	gbp::{Allowance, Snapshot},
	prices::{Item, Scope, Start, Wallet},
	tokens::{Charge, ChargePage},
};
use sqlx::SqliteConnection;
use uuid::Uuid;

pub use crate::store::{
	tokens::{Charged, Entry, Flow, FlowKind, Kickback, Kind, Multiplier, Owed},
	usage::Cost,
	users::User,
};
use crate::{
	Panel, Refused,
	store::{
		gmbs as gmbs_db,
		tokens::{self as db, REVIEW_ARCHIVE},
		usage, users, wallet as wallet_db,
	},
	wallet::{Banked, Spend},
};

/// How many days `usage` reads, today's included.
pub const USAGE_DAYS: i64 = 30;

/// A catalog item, what its units cost us and the admin's multiplier over it.
#[derive(Clone, Debug)]
pub struct Priced {
	pub item: Item,
	pub multiplier: Multiplier,
	pub cost: Cost,
}

impl Priced {
	/// Millionths of a dollar for [`Item::per`] units.
	pub fn price(&self) -> i64 {
		Rate::new(self.cost.usd_micros, self.multiplier.permille).price()
	}
}

/// A person's money as they read it, in millionths of a dollar.
#[derive(Clone, Debug)]
pub struct Money {
	pub credits: i64,
	/// What an action they start reaches: credits and their wallet, less what banking has not counted.
	pub reach: i64,
	pub bank: Banked,
	/// A token's worth.
	pub rate: i64,
	pub kickbacks: Vec<Kickback>,
}

/// A user's credits, renewed, beside every charge to them.
#[derive(Clone, Debug)]
pub struct Holder {
	pub user: User,
	pub first_seen: Timestamp,
	pub balance: i64,
	pub spent: i64,
}

/// An admin's change to a balance.
#[derive(Clone, Debug)]
pub enum Change {
	/// To `n`, 0 or more.
	Set { n: i64, note: Option<String> },
	/// `n`, 1 or more: a sale is one, its reference in the note.
	Add { n: i64, note: Option<String> },
	/// Owed until claimed, 1 or more; the note says what for.
	Grant { n: i64, note: String },
}

/// Charges of one UTC day, and what they took, in millionths of a dollar.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UsageDay {
	pub day: Date,
	pub charges: i64,
	pub usd_micros: i64,
}

/// Whether the import has opened tokens and GMBs.
pub(crate) async fn is_open(conn: &mut SqliteConnection) -> eyre::Result<bool> {
	Ok(db::cursor(conn).await?.is_some())
}

impl Panel {
	pub fn renewal(&self) -> &Renewal {
		&self.renewal
	}

	/// Resolves when something review_archive's snapshot carries has changed since it was last
	/// awaited.
	pub async fn snapshot_due(&self) {
		self.snapshot_due.notified().await;
	}

	/// What concierge just told the `/api/v1` gate of a user.
	pub async fn user_seen(&self, user: &User, now: Timestamp) -> eyre::Result<()> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection to record a user")?;
		users::seen(&mut conn, user, now, now).await
	}

	pub async fn user(&self, user: Uuid) -> eyre::Result<Option<User>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection to read a user")?;
		users::get(&mut conn, user).await
	}

	/// The one user last seen with `email`.
	pub async fn user_by_email(&self, email: &str) -> eyre::Result<Result<Uuid, Refused>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection to find a user")?;
		match users::by_email(&mut conn, email).await?.as_slice() {
			[one] => Ok(Ok(*one)),
			[] => Ok(Err(Refused::Invalid(format!("no user {email}: they sign in to the conductor first")))),
			many => eyre::bail!("{} users are {email}: {many:?}", many.len()),
		}
	}

	/// The user's money as they read it: credits renewed, their wallet as banking reads it for what they start
	/// themselves less what it has not counted yet, a token's worth, and their kick-backs not claimed yet.
	pub async fn tokens(&self, user: Uuid, now: Timestamp) -> eyre::Result<Result<Money, Refused>> {
		let room = self.room(Wallet { user, start: Start::Person }).await?;
		let mut tx = self.store.begin_write().await?;
		if !is_open(&mut tx).await? {
			return Ok(Err(Refused::Closed));
		}
		let reach = room.reach(&mut tx, &self.renewal, now).await?;
		let pending = db::pending(&mut tx, user).await?;
		let rate = wallet_db::rate(&mut tx).await?;
		tx.commit().await.wrap_err("committing a renewal")?;
		Ok(Ok(Money {
			credits: reach.credits,
			reach: reach.total(),
			bank: room.bank,
			rate,
			kickbacks: pending,
		}))
	}

	/// The user's kick-backs into their credits: as [`Self::tokens`] then.
	pub async fn claim(&self, user: Uuid, now: Timestamp) -> eyre::Result<Result<Money, Refused>> {
		let mut tx = self.store.begin_write().await?;
		if !is_open(&mut tx).await? {
			return Ok(Err(Refused::Closed));
		}
		db::renewed(&mut tx, user, now, &self.renewal).await?;
		let added = db::claim(&mut tx, user, now).await?;
		tx.commit().await.wrap_err("committing a claim")?;
		if added > 0 {
			self.snapshot_due.notify_one();
		}
		self.tokens(user, now).await
	}

	/// Up to `limit` of the user's ledger before the entry `before`, newest first: each row with what it
	/// debited their wallet.
	pub async fn ledger(&self, user: Uuid, before: Option<i64>, limit: i64) -> eyre::Result<Result<Vec<(i64, Entry, i64)>, Refused>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a ledger")?;
		if !is_open(&mut conn).await? {
			return Ok(Err(Refused::Closed));
		}
		let rows = db::ledger(&mut conn, user, before, limit).await?;
		let debited: BTreeMap<i64, i64> = wallet_db::debited(&mut conn, &rows.iter().map(|(id, _)| *id).collect::<Vec<_>>()).await?.into_iter().collect();
		Ok(Ok(rows.into_iter().map(|(id, e)| (id, e, debited.get(&id).copied().unwrap_or(0))).collect())) // a row without a debit took credits alone
	}

	/// The user's charges by UTC day, over the [`USAGE_DAYS`] up to `now`, oldest first.
	pub async fn usage(&self, user: Uuid, now: Timestamp) -> eyre::Result<Result<Vec<UsageDay>, Refused>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for usage")?;
		if !is_open(&mut conn).await? {
			return Ok(Err(Refused::Closed));
		}
		let today = now.to_zoned(TimeZone::UTC).date();
		let first = today.checked_sub(jiff::Span::new().days(USAGE_DAYS - 1)).wrap_err("30 days before today")?;
		let since = first.to_zoned(TimeZone::UTC).wrap_err("a day's start")?.timestamp();
		let epoch_day = |d: Date| d.to_zoned(TimeZone::UTC).map(|z| z.timestamp().as_second().div_euclid(86_400));
		let charged = db::charges_by_day(&mut conn, user, since).await?;
		first
			.series(jiff::Span::new().days(1))
			.take(USAGE_DAYS as usize)
			.map(|day| {
				let n = epoch_day(day).wrap_err("a day's start")?;
				// a day without a charge row charged nothing
				let (charges, usd_micros) = charged.iter().find(|(d, ..)| *d == n).map_or((0, 0), |&(_, c, t)| (c, t));
				Ok(UsageDay { day, charges, usd_micros })
			})
			.collect::<eyre::Result<_>>()
			.map(Ok)
	}

	/// Everyone's ledger and the grants given between `from` and `to`, oldest first.
	pub async fn flows(&self, from: Timestamp, to: Timestamp) -> eyre::Result<Result<Vec<Flow>, Refused>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for the flows")?;
		if !is_open(&mut conn).await? {
			return Ok(Err(Refused::Closed));
		}
		Ok(Ok(db::flows(&mut conn, from, to).await?))
	}

	/// Everyone's balance, renewed, beside when they were first seen.
	pub async fn holders(&self, now: Timestamp) -> eyre::Result<Result<Vec<Holder>, Refused>> {
		let mut tx = self.store.begin_write().await?;
		if !is_open(&mut tx).await? {
			return Ok(Err(Refused::Closed));
		}
		let mut out = Vec::new();
		for (u, first_seen) in users::all(&mut tx).await? {
			let balance = db::renewed(&mut tx, u.user_id, now, &self.renewal).await?;
			let spent = db::spent(&mut tx, u.user_id).await?;
			out.push(Holder {
				user: u,
				first_seen,
				balance,
				spent,
			});
		}
		tx.commit().await.wrap_err("committing renewals")?;
		Ok(Ok(out))
	}

	/// An admin (`by`, their email) changes the user's balance, or owes them a grant: the
	/// balance then.
	pub async fn change_balance(&self, user: Uuid, change: Change, by: &str, now: Timestamp) -> eyre::Result<Result<i64, Refused>> {
		let mut tx = self.store.begin_write().await?;
		if !is_open(&mut tx).await? {
			return Ok(Err(Refused::Closed));
		}
		if !users::exists(&mut tx, user).await? {
			return Ok(Err(Refused::NotFound));
		}
		let balance = db::renewed(&mut tx, user, now, &self.renewal).await?;
		let note = |n: Option<String>| n.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
		let (kind, delta, note) = match change {
			Change::Set { n, note: why } if n >= 0 => (Kind::Set, n - balance, note(why)),
			Change::Add { n, note: why } if n >= 1 => (Kind::Add, n, note(why)),
			Change::Grant { n, note: why } if n >= 1 => {
				let Some(why) = note(Some(why)) else {
					return Ok(Err(Refused::Invalid("a grant says what it is for, in its note".into())));
				};
				let grant = Owed::Grant { by: by.to_owned(), note: why };
				db::owe(&mut tx, user, now, n, &grant).await?;
				let pending = db::pending(&mut tx, user).await?;
				self.tell_kickback(&mut tx, user, &pending, now).await?;
				tx.commit().await.wrap_err("committing a grant")?;
				tracing::info!(user_id = %user, by, n, "tokens granted");
				return Ok(Ok(balance));
			}
			_ => return Ok(Err(Refused::Invalid("a balance is set to 0 or more; adds and grants are 1 or more".into()))),
		};
		let entry = Entry {
			at: now,
			delta,
			kind,
			charged: None,
			cost: None,
			by: Some(by.to_owned()),
			note,
		};
		db::append(&mut tx, user, &entry).await?;
		tx.commit().await.wrap_err("committing a balance change")?;
		tracing::info!(user_id = %user, by, kind = kind.as_str(), delta, "balance changed");
		self.snapshot_due.notify_one();
		Ok(Ok(balance + delta))
	}

	/// Every item, in the catalog's order, with its cost and multiplier where set.
	pub async fn prices(&self) -> eyre::Result<Vec<Priced>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for the prices")?;
		let (mut multipliers, mut costs) = (db::multipliers(&mut conn).await?, usage::costs(&mut conn).await?);
		Ok(Item::all()
			.map(|item| Priced {
				item,
				multiplier: multipliers.remove(&item).expect("init_rates multiplies every item on open"),
				cost: costs.remove(&item).expect("init_rates costs every item on open"),
			})
			.collect())
	}

	/// What `user` reads before they spend: the prices, and above what an action asks them first.
	pub async fn spending(&self, user: Uuid) -> eyre::Result<(BTreeMap<Item, i64>, i64)> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a person's spending")?;
		let prices = db::rates(&mut conn).await?.into_iter().map(|(item, r)| (item, r.price())).collect();
		Ok((prices, db::confirm_above(&mut conn, user).await?))
	}

	pub async fn set_confirm_above(&self, user: Uuid, tokens: i64) -> eyre::Result<Result<(), Refused>> {
		if tokens < 0 {
			return Ok(Err(Refused::Invalid(format!("{tokens} tokens: ask above 0 or more"))));
		}
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a person's settings")?;
		db::set_confirm_above(&mut conn, user, tokens).await?;
		Ok(Ok(()))
	}

	/// An admin (`by`, their email) multiplies each item given at 0 thousandths or more, `None`
	/// refusing it, and costs each at 0 µ$ or more, `None` unknown: every one, or none. An item is
	/// sold while it has both.
	pub async fn set_prices(&self, multipliers: &[(Item, i64)], costs: &[(Item, i64)], by: &str, now: Timestamp) -> eyre::Result<Result<(), Refused>> {
		if multipliers.iter().chain(costs).any(|(_, n)| *n < 0) {
			return Ok(Err(Refused::Invalid("a multiplier and a cost are 0 or more".to_owned())));
		}
		let mut tx = self.store.begin_write().await?;
		for (item, n) in multipliers {
			db::set_multiplier(&mut tx, *item, *n, by, now).await?;
		}
		for (item, n) in costs {
			usage::set_cost(&mut tx, *item, *n, by, now).await?;
		}
		tx.commit().await.wrap_err("committing the prices")?;
		tracing::info!(by, ?multipliers, ?costs, "prices set");
		self.snapshot_due.notify_one();
		Ok(Ok(()))
	}

	/// Where review_archive's next page of charges starts; `None` before the import.
	pub async fn charges_after(&self) -> eyre::Result<Option<i64>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for the charges' cursor")?;
		db::cursor(&mut conn).await
	}

	/// A page of review_archive's charges, asked for after `after`, into the ledger, and the
	/// cursor moved to its `next`, in one write transaction. A page that does not start at the
	/// cursor, or names a payer the conductor does not know, fails whole: nothing is written and
	/// the cursor stays. How many charges were taken.
	pub async fn take_charges(&self, page: ChargePage, after: i64, now: Timestamp) -> eyre::Result<usize> {
		let last = page.charges.last().map_or(after, |c| c.id);
		eyre::ensure!(page.next == last, "review_archive answered next {} for a page ending at {last}", page.next);
		let mut prev = after;
		for c in &page.charges {
			eyre::ensure!(c.id > prev, "charge {} after {prev}: ids ascend past the cursor", c.id);
			eyre::ensure!(!c.used.is_empty() && c.used.values().all(|n| *n > 0), "charge {} used {:?}", c.id, c.used);
			let distinct: BTreeSet<_> = c.payers.iter().collect();
			eyre::ensure!(!c.payers.is_empty() && distinct.len() == c.payers.len(), "charge {}: payers {:?}", c.id, c.payers);
			prev = c.id;
		}
		if page.charges.is_empty() {
			return Ok(0);
		}
		let mut rooms = BTreeMap::new();
		for p in page.charges.iter().filter(|c| !c.kick_back).flat_map(|c| &c.payers) {
			if !rooms.contains_key(p) {
				// r[impl wallet.automated]
				rooms.insert(*p, self.room(Wallet { user: *p, start: Start::Automation }).await?);
			}
		}
		let mut tx = self.store.begin_write().await?;
		match db::cursor(&mut tx).await? {
			Some(at) if at == after => {}
			at => eyre::bail!("a page of charges after {after}, the cursor at {at:?}"),
		}
		let mut owed = BTreeSet::new();
		for c in &page.charges {
			let mut reaches = Vec::with_capacity(c.payers.len());
			for p in &c.payers {
				eyre::ensure!(users::exists(&mut tx, *p).await?, "charge {}: payer {p} is no user here", c.id);
				// a charge owed back at once is the house's: credits alone, never a wallet
				let reach = match c.kick_back {
					true => db::renewed(&mut tx, *p, now, &self.renewal).await?,
					false => rooms[p].reach(&mut tx, &self.renewal, now).await?.total(),
				};
				reaches.push((*p, reach));
			}
			let label = Charged {
				service: REVIEW_ARCHIVE.to_owned(),
				key: c.key.clone(),
				label: Some(c.label.clone()),
			};
			let cost = charge_cost(&mut tx, c).await?;
			let spent = charge_price(&mut tx, c).await?;
			let paid = split(spent, &reaches);
			let short = spent - paid.iter().map(|(_, p)| p).sum::<i64>();
			if short > 0 {
				tracing::info!(charge = c.id, short, "a charge past its payers' reach, clamped");
			}
			for (p, n) in paid {
				let cost = cost.map(|cost| (cost * n).div_euclid(spent));
				if c.kick_back {
					let entry = Entry {
						at: c.at,
						delta: -n,
						kind: Kind::Charge,
						charged: Some(label.clone()),
						cost,
						by: None,
						note: None,
					};
					db::append(&mut tx, p, &entry).await?;
					if n > 0 {
						db::owe(&mut tx, p, c.at, n, &Owed::Charge(label.clone())).await?;
						owed.insert(p);
					}
					continue;
				}
				let spend = Spend {
					at: c.at,
					label: label.clone(),
					cost,
				};
				let charged = rooms[&p].spend_up_to(&mut tx, &self.renewal, n, spend).await?;
				assert_eq!(charged, n, "split within each payer's reach");
			}
		}
		for p in owed {
			let pending = db::pending(&mut tx, p).await?;
			self.tell_kickback(&mut tx, p, &pending, now).await?;
		}
		eyre::ensure!(db::move_cursor(&mut tx, after..page.next).await?, "the charges' cursor moved meanwhile");
		tx.commit().await.wrap_err("committing a page of charges")?;
		self.spent();
		Ok(page.charges.len())
	}

	/// What review_archive is told: what each person's walks reach — credits renewed in the transaction
	/// that reads the cursor, and what is allocated to SA (docs/spec/wallet.md); `None` before the import.
	pub async fn snapshot(&self, now: Timestamp) -> eyre::Result<Option<Snapshot>> {
		let people = {
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection for the snapshot's people")?;
			users::all(&mut conn).await?
		};
		// r[impl wallet.automated]
		let rooms = futures::future::try_join_all(people.iter().map(|(u, _)| {
			self.room(Wallet {
				user: u.user_id,
				start: Start::Automation,
			})
		}))
		.await?;
		let mut tx = self.store.begin_write().await?;
		let Some(charges_through) = db::cursor(&mut tx).await? else {
			return Ok(None);
		};
		let mut balances = BTreeMap::new();
		for room in &rooms {
			balances.insert(room.wallet.user, room.reach(&mut tx, &self.renewal, now).await?.total());
		}
		self.tell_low(&mut tx, &balances, now).await?;
		let gmbs = gmbs_db::managed(&mut tx).await?;
		let dearest = db::rates(&mut tx)
			.await?
			.into_iter()
			.filter(|(i, _)| i.scope() == Scope::ReviewArchive)
			.map(|(_, r)| r.price())
			.max()
			.expect("init_rates terms every walk step on open");
		tx.commit().await.wrap_err("committing the snapshot's renewals")?;
		// at the dearest step: a walk's mix of steps never spends past reach
		let allowances = balances
			.into_iter()
			.map(|(u, b)| (u, if dearest == 0 { Allowance::Unbounded } else { Allowance::Steps(b.div_euclid(dearest)) }))
			.collect();
		Ok(Some(Snapshot { gmbs, allowances, charges_through }))
	}
}

/// What `c`'s run is charged: each item at its cost in effect when the run ended, times its multiplier now.
async fn charge_price(conn: &mut SqliteConnection, c: &Charge) -> eyre::Result<i64> {
	let mut total = 0;
	for (&item, &units) in &c.used {
		let cost = usage::cost_at(conn, item, c.at)
			.await?
			.ok_or_else(|| eyre::eyre!("charge {}: {item} had no cost at {}", c.id, c.at))?;
		let rate = Rate::new(cost, db::rate(conn, item).await?.multiplier);
		total += (units * rate.price() + item.per() - 1).div_euclid(item.per());
	}
	Ok(total)
}

/// What `c`'s run cost us, at the costs in effect when it ended; `None` while one of its items had none.
async fn charge_cost(conn: &mut SqliteConnection, c: &Charge) -> eyre::Result<Option<i64>> {
	let mut total = 0;
	for (&item, &units) in &c.used {
		let Some(cost) = usage::cost_at(conn, item, c.at).await? else { return Ok(None) };
		total += (units * cost).div_euclid(item.per());
	}
	Ok(Some(total))
}
