//! A study's pull, sold per unit each listing spends of the Via it names, at the admin's price of its
//! item ([`ListingAsk`]), times [`UNSHARED_PREMIUM`] for a study whose lattice no other shares: a point's.
//!
//! ```text
//! pull(by, area, via): the person's turn held, the prices read, their reach its budget (crate::wallet)
//!   ─ each listing placement says the study lacks bought (bought.rs, Purse::Pull), on the person's own Maps
//!     keys first, refused past the budget ─ paid(study, end): what it spent charged; a failed pull's to
//!     credits alone and owed back whole, as a failed walk's is; the turn let go
//! quoted(area): each Via's unit price, nothing held
//! ```

use std::{collections::BTreeMap, sync::Mutex};

use eyre::WrapErr;
use gmaps_scan_core::{Area, Ask, Fields, Via};
use jiff::Timestamp;
use sa_core::prices::{UNSHARED_PREMIUM, Unpaid};
use sa_wire::prices::{Item, ListingAsk, Wallet};
use strum::VariantArray;
use uuid::Uuid;

use crate::{
	Panel, Refused,
	bought::{Afforded, BuyError, listing_item},
	store::tokens::{self as ledger, Charged},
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
	/// Its area a point's, priced at the premium.
	unshared: bool,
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
			need += self.most(a)?;
		}
		match need > self.reach.total() {
			true => Err(BuyError::Unpaid(self.unaffordable(need))),
			false => Ok(()),
		}
	}

	/// The most `a` is charged, in millionths of a dollar.
	pub fn most(&self, a: &Ask) -> Result<i64, BuyError> {
		Ok(self.rates[&crate::bought::item(a, self.via)].0 * i64::from(gmaps_scan_listing::most(a, self.via)?.units))
	}

	/// What a person is told when the pull needs more than reaches.
	fn unaffordable(&self, need: i64) -> Unpaid {
		self.room.short(&self.reach, need).told(|short| format!("this pull of {}: {short}", self.via))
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

	/// What study `sha`'s pull bought, charged; one that failed is owed back whole.
	pub async fn paid(self, sha: &str, end: End) -> eyre::Result<()> {
		let Self {
			panel,
			room,
			rates,
			bought,
			turn,
			via,
			unshared,
			..
		} = self;
		let user = room.wallet.user;
		let bought = bought.into_inner().expect("never poisoned: no panic while held");
		let price: i64 = bought.iter().map(|(i, n)| rates[i].0 * n).sum();
		let cost: i64 = bought.iter().map(|(i, n)| rates[i].1 * n).sum();
		if price == 0 {
			drop(turn);
			return Ok(());
		}
		let what = bought.iter().map(|(i, n)| format!("{n} {} × {}", i.unit(), i.title())).collect::<Vec<_>>().join(", ");
		let label = Charged {
			service: Item::from(ListingAsk::Places).tool().to_owned(),
			key: sha.to_owned(),
			label: Some(format!("Study pull of {via} · {what}")),
		};
		let spend = Spend {
			at: Timestamp::now(),
			label,
			cost: Some(cost),
			of: bought.into_iter().collect(),
			unshared,
		};
		let mut tx = panel.store.begin_write().await?;
		let charged = match end {
			End::Failed => room.kick_back(&mut tx, &panel.renewal, price, spend).await?,
			End::Bought => room.spend_up_to(&mut tx, &panel.renewal, price, spend).await?,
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
	/// On what it bought: all the study lacked, or what its budget reached past the first round.
	Bought,
	Failed,
}

/// A unit's price for a study of `area`, of the rate's.
fn priced(rate: i64, area: &Area) -> i64 {
	match area {
		Area::City { .. } => rate,
		Area::Point { .. } => unshared(rate),
	}
}

/// A unit's price, of the rate's, for a study whose lattice nobody else shares.
pub(crate) fn unshared(rate: i64) -> i64 {
	(rate * UNSHARED_PREMIUM + 999).div_euclid(1000)
}

impl Panel {
	/// What a pull of a study over `area` pays each Via's unit at most.
	pub async fn quoted(&self, area: &Area) -> eyre::Result<Vec<(Via, i64)>> {
		let mut tx = self.store.begin_write().await?;
		let mut prices = Vec::new();
		for via in Via::VARIANTS {
			let mut most = 0;
			for fields in [Fields::Ids, Fields::Described] {
				most = most.max(ledger::rate(&mut tx, listing_item(fields, *via).into()).await?.price());
			}
			prices.push((*via, priced(most, area)));
		}
		tx.commit().await.wrap_err("committing a quote's read")?;
		Ok(prices)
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
			unshared: matches!(area, Area::Point { .. }),
			turn,
		}))
	}
}
