//! A study's pull, sold per unit each listing spends of the Via it names, at the admin's price of its
//! item ([`ListingAsk`]), times [`UNSHARED_PREMIUM`] for a study whose lattice no other shares: a point's.
//!
//! ```text
//! pull(by, area, via): the person's turn held, the prices read, their reach its budget (crate::wallet)
//!   ─ since(study): when its first pull since its last whole one began
//!   ─ each listing placement says the study lacks bought (bought.rs, Purse::Pull), on the person's own Maps
//!     keys first, refused past the budget ─ paid(study, end): what it spent charged; a failed pull's to
//!     credits alone and owed back whole, as a failed walk's is; one that stopped short keeps its `since` for the next to
//!     resume, a whole one forgets it; the turn let go
//! quoted(area, study): each Via's unit price, and the `since` the next pull asks again before, nothing held
//! ```

use std::{collections::BTreeMap, sync::Mutex};

use eyre::WrapErr;
use gmaps_scan_core::{Area, Ask, Fields, Via};
use jiff::Timestamp;
use sa_core::prices::UNSHARED_PREMIUM;
use sa_wire::prices::{Item, ListingAsk, Wallet};
use strum::VariantArray;
use uuid::Uuid;

use crate::{
	Panel, Refused,
	bought::{Afforded, BuyError, listing_item},
	store::{
		self,
		tokens::{self as ledger, Charged, Entry, Kind, Owed},
	},
	tokens::is_open,
	wallet::{Reach, Room, Spend},
};

/// A pull held for its person: no other buy of theirs on our accounts passes on this reach until it is
/// paid.
pub struct Pull {
	panel: Panel,
	room: Room,
	pub via: Via,
	/// Each listing item's price a unit for this study, its premium in, and its cost to us a unit.
	rates: BTreeMap<Item, (i64, i64)>,
	/// What the room reached when it began.
	reach: Reach,
	/// What it bought on our accounts so far: units of each item.
	bought: Mutex<BTreeMap<Item, i64>>,
	turn: tokio::sync::OwnedMutexGuard<()>,
}
impl Pull {
	pub(crate) fn user(&self) -> Uuid {
		self.room.wallet.user
	}

	/// Whether its reach affords every one of `asks` at the most it spends, as if none were answered on
	/// the person's own keys: a pull's first round, which is certain.
	pub fn affords(&self, asks: &[Ask]) -> Result<(), BuyError> {
		let mut need = 0;
		for a in asks {
			need += self.rates[&crate::bought::item(a, self.via)].0 * i64::from(gmaps_scan_listing::most(a, self.via)?.units);
		}
		match need > self.reach.total() {
			true => Err(BuyError::Unpaid(self.unaffordable(need))),
			false => Ok(()),
		}
	}

	/// What a person is told when the pull needs more than reaches.
	fn unaffordable(&self, need: i64) -> String {
		format!("this pull of {}: {}", self.via, self.room.short(&self.reach, need))
	}

	/// Room for `most` units of `item`, refused past reach.
	pub(crate) fn afford(&self, item: Item, most: u32) -> Result<Afforded, BuyError> {
		let (price, cost) = self.rates[&item];
		let spent: i64 = self.bought.lock().expect("never poisoned: no panic while held").iter().map(|(i, n)| self.rates[i].0 * n).sum();
		if spent + price * i64::from(most) > self.reach.total() {
			return Err(BuyError::Unpaid(self.unaffordable(spent + price * i64::from(most))));
		}
		Ok(Afforded::counted(item, price, cost))
	}

	/// `units` of what `a` made room for, counted: millionths of a dollar.
	pub(crate) fn count(&self, a: &Afforded, units: i64) -> i64 {
		*self.bought.lock().expect("never poisoned: no panic while held").entry(a.item).or_default() += units;
		a.price * units
	}

	/// When the first pull of `study` since its last whole one began: what is fetched before it is
	/// bought again, and what is fetched since is what a pull that stopped part-way already paid for.
	pub async fn since(&self, study: &str) -> eyre::Result<Timestamp> {
		let mut tx = self.panel.store.begin_write().await?;
		let since = store::placement::began(&mut tx, study, Timestamp::now()).await?;
		tx.commit().await.wrap_err("committing a pull's beginning")?;
		Ok(since)
	}

	/// What study `sha`'s pull bought, charged; one that failed is the house's: charged to credits alone,
	/// all of it owed back, so it never reaches a wallet.
	pub async fn paid(self, sha: &str, end: End) -> eyre::Result<()> {
		let Self {
			panel,
			room,
			rates,
			bought,
			turn,
			via,
			..
		} = self;
		let user = room.wallet.user;
		let bought = bought.into_inner().expect("never poisoned: no panic while held");
		let price: i64 = bought.iter().map(|(i, n)| rates[i].0 * n).sum();
		let cost: i64 = bought.iter().map(|(i, n)| rates[i].1 * n).sum();
		let mut tx = panel.store.begin_write().await?;
		if end == End::Whole {
			store::placement::ended(&mut tx, sha).await?;
		}
		if price == 0 {
			tx.commit().await.wrap_err("committing a pull's end")?;
			drop(turn);
			return Ok(());
		}
		let what = bought.iter().map(|(i, n)| format!("{n} {} × {}", i.unit(), i.title())).collect::<Vec<_>>().join(", ");
		let label = Charged {
			service: Item::from(ListingAsk::Places).tool().to_owned(),
			key: sha.to_owned(),
			label: Some(format!("Study pull of {via} · {what}")),
		};
		let at = Timestamp::now();
		let charged = match end {
			End::Failed => {
				let credits = ledger::renewed(&mut tx, user, at, &panel.renewal).await?.min(price);
				let entry = Entry {
					at,
					delta: -credits,
					kind: Kind::Charge,
					charged: Some(label.clone()),
					cost: Some(cost),
					by: None,
					note: None,
				};
				ledger::append(&mut tx, user, &entry).await?;
				if credits > 0 {
					ledger::owe(&mut tx, user, at, credits, &Owed::Charge(label)).await?;
				}
				credits
			}
			End::Whole | End::Short => room.spend_up_to(&mut tx, &panel.renewal, price, Spend { at, label, cost: Some(cost) }).await?,
		};
		tx.commit().await.wrap_err("committing a pull's charge")?;
		drop(turn);
		tracing::info!(user_id = %user, usd_micros = charged, failed = end == End::Failed, "a study's pull charged");
		panel.spent();
		Ok(())
	}
}

/// How a pull ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum End {
	/// Nothing the study lacks at its reach is left.
	Whole,
	/// Its budget ran out past its first round, on what it bought.
	Short,
	Failed,
}

/// A unit's price for a study of `area`, of the rate's.
fn priced(rate: i64, area: &Area) -> i64 {
	match area {
		Area::City { .. } => rate,
		Area::Point { .. } => (rate * UNSHARED_PREMIUM + 999).div_euclid(1000),
	}
}

impl Panel {
	/// What a pull of study `sha` over `area` pays each Via's unit at most, and what it asks again:
	/// whatever was fetched before the `since` returned.
	pub async fn quoted(&self, area: &Area, sha: &str) -> eyre::Result<(Vec<(Via, i64)>, Timestamp)> {
		let mut tx = self.store.begin_write().await?;
		let mut prices = Vec::new();
		for via in Via::VARIANTS {
			let mut most = 0;
			for fields in [Fields::Ids, Fields::Described] {
				most = most.max(ledger::rate(&mut tx, listing_item(fields, *via).into()).await?.price());
			}
			prices.push((*via, priced(most, area)));
		}
		let since = store::placement::since(&mut tx, sha).await?;
		tx.commit().await.wrap_err("committing a quote's read")?;
		Ok((prices, since.unwrap_or_else(Timestamp::now)))
	}

	/// A pull of a study of `area` over `via`, for `by`.
	pub async fn pull(&self, by: Wallet, area: &Area, via: Via) -> eyre::Result<Result<Pull, Refused>> {
		let turn = self.purses.lock().expect("never poisoned: no panic while held").entry(by.user).or_default().clone();
		let turn = turn.lock_owned().await;
		let room = self.room(by).await?;
		let mut tx = self.store.begin_write().await?;
		if !is_open(&mut tx).await? {
			return Ok(Err(Refused::Closed));
		}
		let mut rates = BTreeMap::new();
		for l in ListingAsk::VARIANTS {
			let item = Item::from(*l);
			let rate = ledger::rate(&mut tx, item).await?;
			rates.insert(item, (priced(rate.price(), area), rate.cost_of(item, 1)));
		}
		let reach = room.reach(&mut tx, &self.renewal, Timestamp::now()).await?;
		tx.commit().await.wrap_err("committing a renewal")?;
		Ok(Ok(Pull {
			panel: self.clone(),
			room,
			via,
			rates,
			reach,
			bought: Mutex::default(),
			turn,
		}))
	}
}
