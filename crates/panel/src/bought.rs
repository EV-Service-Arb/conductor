//! What a study's pull and a scan buy — a listing or a place of the Via its run names (gmaps_scan_listing),
//! the Maps pack at a scan's point (gmaps_scan_pack) — and keyword data (gmaps_scan_keywords), each through
//! the queries cache under its ask's `Key` and paid from a [`Purse`].
//!
//! ```text
//! ask ─ its Key's text, its SHA-256 the key (gop) ─ claim ─┬─ held, fetched since ─▶ served, nothing charged
//!                                                          └─ granted ─▶ afforded: its item's price × the most it spends
//!   ─▶ answered: Places on the person's own Maps keys first (free), then the rotation's, a spent key sat out;
//!      DataForSEO, the Maps pack, keyword data on our accounts
//!   ─▶ kept: a lattice's listing beside its node, a described listing's places each as a place
//!   ─▶ charged its units × the price: at the buy, or counted by the pull
//! ```

use std::time::Duration;

use eyre::WrapErr;
use gmaps_scan_core::{Ask, Fields, Key as AskKey, Listed, Listee, Via, keywords, pack::PackAt};
use gmaps_scan_keywords::Keywords;
use gmaps_scan_listing::Listings;
use gmaps_scan_pack::Packs;
use jiff::Timestamp;
use sa_core::{
	queries_cache::{Claim, Key, LEASE, Scheme},
	usage::{Bill, Billed},
};
use sa_places::{Payer, QueriesCache};
use sa_wire::prices::{Item, KeywordsAsk, ListingAsk, MapsAsk, PlaceAsk, Wallet};
use serde_json::Value;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
	Panel, Refused,
	placement::Pull,
	store::tokens::{self as ledger, Charged},
	tokens::is_open,
	wallet::{Room, Spend},
};

/// Why an ask was not answered.
#[derive(Debug, thiserror::Error)]
pub enum BuyError {
	/// What the person reaches does not cover it.
	#[error("{0}")]
	Unpaid(String),
	/// This ask alone was refused, and billed nothing.
	#[error("{0}")]
	Refused(String),
	/// Nothing more is asked until a person fixes what this says.
	#[error("{0}")]
	Run(String),
	/// The store failed.
	#[error(transparent)]
	Failed(#[from] eyre::Report),
}

impl From<gmaps_scan_pack::Refused> for BuyError {
	fn from(r: gmaps_scan_pack::Refused) -> Self {
		match r {
			gmaps_scan_pack::Refused::Ask(why) => Self::Refused(why),
			gmaps_scan_pack::Refused::Run(why) => Self::Run(why),
		}
	}
}

impl From<gmaps_scan_keywords::Refused> for BuyError {
	fn from(r: gmaps_scan_keywords::Refused) -> Self {
		match r {
			gmaps_scan_keywords::Refused::Ask(why) => Self::Refused(why),
			gmaps_scan_keywords::Refused::Run(why) => Self::Run(why),
		}
	}
}

/// A spent key reaches here only where no other is asked: its sentence is the run's.
impl From<gmaps_scan_listing::Refused> for BuyError {
	fn from(r: gmaps_scan_listing::Refused) -> Self {
		match r {
			gmaps_scan_listing::Refused::Ask(why) => Self::Refused(why),
			r @ (gmaps_scan_listing::Refused::Run(_) | gmaps_scan_listing::Refused::Key(_)) => Self::Run(r.to_string()),
		}
	}
}

impl From<sa_places::Error> for BuyError {
	fn from(e: sa_places::Error) -> Self {
		match e {
			sa_places::Error::Unpaid(why) => Self::Unpaid(why),
			sa_places::Error::Exhausted(out) if out.is_empty() => Self::Run("Google Places is asked on a Maps key, and none is set here".to_owned()),
			e @ (sa_places::Error::Exhausted(_) | sa_places::Error::Unbought) => Self::Run(e.to_string()),
			e => Self::Failed(eyre::eyre!(e)),
		}
	}
}

/// Who pays what an ask spends on our accounts.
#[derive(Clone, Copy)]
pub enum Purse<'a> {
	/// The person, at each buy, their turn held from its reach read to its charge.
	Of(Wallet),
	/// A study's pull, which holds its person's turn, counts what it spends and charges it at its end.
	Pull(&'a Pull),
}
impl Purse<'_> {
	fn user(&self) -> Uuid {
		match self {
			Self::Of(by) => by.user,
			Self::Pull(p) => p.user(),
		}
	}

	/// Room for `most` units of `item`, refused past what the purse holds.
	async fn afford(&self, panel: &Panel, item: Item, most: u32) -> Result<Afforded, BuyError> {
		let by = match self {
			Self::Pull(p) => return p.afford(item, most),
			Self::Of(by) => *by,
		};
		let turn = panel.purses.lock().expect("never poisoned: no panic while held").entry(by.user).or_default().clone();
		let turn = turn.lock_owned().await;
		let room = panel.room(by).await?;
		let mut tx = panel.store.begin_write().await?;
		if !is_open(&mut tx).await? {
			return Err(BuyError::Unpaid(Refused::Closed.to_string()));
		}
		let rate = ledger::rate(&mut tx, item).await?;
		let reach = room.reach(&mut tx, &panel.renewal, Timestamp::now()).await?;
		tx.commit().await.wrap_err("committing a renewal")?;
		let need = rate.price() * i64::from(most);
		if reach.total() < need {
			return Err(BuyError::Unpaid(format!("{} · {}: {}", item.tool_title(), item.title(), room.short(&reach, need))));
		}
		Ok(Afforded {
			item,
			price: rate.price(),
			cost: rate.cost_of(item, 1),
			held: Some((room, turn)),
		})
	}

	/// `units` of what `a` made room for, bought as `key`, charged: millionths of a dollar.
	async fn charge(&self, panel: &Panel, a: Afforded, units: u32, key: Key, label: &str) -> eyre::Result<i64> {
		let units = i64::from(units);
		let Some((room, turn)) = a.held else {
			let Self::Pull(p) = self else { unreachable!("a purse of its own holds its room") };
			return Ok(p.count(&a, units));
		};
		let spend = Spend {
			at: Timestamp::now(),
			label: Charged {
				service: a.item.tool().to_owned(),
				key: key.to_string(),
				label: Some(label.to_owned()),
			},
			cost: Some(a.cost * units),
			of: vec![(a.item, units)],
			unshared: false,
		};
		let mut tx = panel.store.begin_write().await?;
		// afforded under the turn: only a feed's charge since can cut it
		let charged = room.spend_up_to(&mut tx, &panel.renewal, a.price * units, spend).await?;
		tx.commit().await.wrap_err("committing a charge")?;
		drop(turn);
		if charged > 0 {
			panel.spent();
		}
		Ok(charged)
	}
}

/// Room in a purse for one buy of `item`.
pub(crate) struct Afforded {
	pub(crate) item: Item,
	/// A unit's, in millionths of a dollar.
	pub(crate) price: i64,
	/// A unit's cost to us, in millionths of a dollar.
	pub(crate) cost: i64,
	/// The person's room and turn; `None`, a pull's, which counts it.
	held: Option<(Room, tokio::sync::OwnedMutexGuard<()>)>,
}

impl Afforded {
	/// Room a pull counted, which holds no turn of its own.
	//@codestyle::skip(swappable-args)
	pub(crate) fn counted(item: Item, price: i64, cost: i64) -> Self {
		Self { item, price, cost, held: None }
	}
}

/// What a buy brought: its answer, what it is billed as, and the room it was afforded on our accounts.
struct Bought {
	answer: Value,
	billed: Billed,
	afforded: Option<Afforded>,
}

/// What `ask` of `via` is charged as.
pub(crate) fn item(ask: &Ask, via: Via) -> Item {
	match ask {
		Ask::Listing { fields, .. } => listing_item(*fields, via).into(),
		Ask::Place { .. } => place_item(via).into(),
		Ask::Pack(_) | Ask::Keywords(_) => unreachable!("a pack or keyword data is no Via's"),
	}
}

/// What a listing of `fields` of `via` is charged as.
pub(crate) fn listing_item(fields: Fields, via: Via) -> ListingAsk {
	match (fields, via) {
		(Fields::Ids, Via::Places) => ListingAsk::PlacesIds,
		(Fields::Described, Via::Places) => ListingAsk::Places,
		(_, Via::DataForSeo) => ListingAsk::DataForSeo,
	}
}

/// What a place of `via` is charged as.
pub(crate) fn place_item(via: Via) -> PlaceAsk {
	match via {
		Via::Places => PlaceAsk::Places,
		Via::DataForSeo => PlaceAsk::DataForSeo,
	}
}

impl Panel {
	/// A listing or a place, as the queries cache holds it fetched since `fresh_since`; else answered by
	/// `via` and kept: of Places on the person's own Maps keys first (`gmail`'s the first, free), then on
	/// the rotation, paid from `purse` as `label`. What it was charged, none when it was held.
	#[expect(clippy::too_many_arguments, reason = "each is the buy's")]
	pub async fn listed(&self, listings: &Listings, ask: &Ask, via: Via, fresh_since: Timestamp, gmail: Option<i64>, purse: Purse<'_>, label: &str) -> Result<Option<i64>, BuyError> {
		let item = item(ask, via);
		let most = gmaps_scan_listing::most(ask, via)?.units;
		let bought = |key: Key| async move {
			let (answer, account, afforded) = match via {
				Via::DataForSeo => {
					let afforded = purse.afford(self, item, most).await?;
					let b = self.renewing(key, listings.answer(ask, via, None)).await??;
					(b, None, Some(afforded))
				}
				Via::Places => {
					let payer = self.payer(purse.user(), gmail, None).await?;
					self.on_keys(listings, ask, item, most, &payer, purse, key).await?
				}
			};
			Ok(Bought {
				billed: Billed {
					item,
					bill: if account.is_some() || via == Via::DataForSeo { Bill::Ours } else { Bill::Theirs },
					account,
					units: i64::from(answer.units),
				},
				answer: answer.answer,
				afforded,
			})
		};
		Ok(self.kept(ask, Some(fresh_since), purse, label, bought).await?.1)
	}

	/// `ask` answered by Places on `payer`'s own keys, then the rotation's, each Google says is spent sat out
	/// and the next asked; with the rotation's account and the room it was afforded, none on their own.
	#[expect(clippy::too_many_arguments, reason = "each is the buy's")]
	async fn on_keys(
		&self,
		listings: &Listings,
		ask: &Ask,
		item: Item,
		most: u32,
		payer: &Payer<'_>,
		purse: Purse<'_>,
		key: Key,
	) -> Result<(gmaps_scan_listing::Bought, Option<String>, Option<Afforded>), BuyError> {
		let mut tried: Vec<Zeroizing<String>> = Vec::new();
		let mut spent: Vec<sa_places::Out> = Vec::new();
		let mut afforded = None;
		//LOOP: each key Google says is spent is tried once, so it ends once one answers or none is left
		loop {
			let (on, account) = match self.google.hand(item, payer, &tried).await {
				Ok(k) => k,
				// a key this buy was refused is out of it, whatever its window says since
				Err(sa_places::Error::Exhausted(out)) => return Err(sa_places::Error::Exhausted(spent.into_iter().chain(out).collect()).into()),
				Err(e) => return Err(e.into()),
			};
			if account.is_some() && afforded.is_none() {
				afforded = Some(purse.afford(self, item, most).await?);
			}
			match self.renewing(key, listings.answer(ask, Via::Places, Some(&on))).await? {
				Ok(b) => return Ok((b, account.clone(), account.and(afforded))),
				Err(gmaps_scan_listing::Refused::Key(why)) => {
					self.google.sit_out(&on, why.clone());
					spent.push(sa_places::Out::Spent(why));
					tried.push(on);
				}
				Err(r) => return Err(r.into()),
			}
		}
	}

	/// The Maps pack `at` asks, as the queries cache holds it fetched since `since`; else answered by `packs`,
	/// kept, and charged to `by` at its item, said as `label`: with what was charged, none when it was held.
	pub async fn pack(&self, packs: &Packs, by: Wallet, at: &PackAt, since: Timestamp, label: &str) -> Result<(Value, Option<i64>), BuyError> {
		let answer = async { Ok(serde_json::to_value(packs.answer(at).await?).expect("a pack serialises")) };
		self.ours(&Ask::Pack(at.clone()), MapsAsk::Pack.into(), by, Some(since), label, answer).await
	}

	/// `ask` as the queries cache holds it, whenever it was fetched; else answered by `keywords`, kept, and
	/// charged to `by` at its item, said as `label`: with what was charged, none when it was held.
	pub async fn keywords(&self, keywords: &Keywords, by: Wallet, ask: &keywords::Ask, label: &str) -> Result<(Value, Option<i64>), BuyError> {
		let item = match ask {
			keywords::Ask::Ideas(_) => KeywordsAsk::Ideas,
			keywords::Ask::Volumes(_) => KeywordsAsk::Volumes,
		};
		let answer = async { Ok(serde_json::to_value(keywords.answer(ask).await?).expect("keywords serialise")) };
		self.ours(&Ask::Keywords(ask.clone()), item.into(), by, None, label, answer).await
	}

	/// `ask`'s answer as the queries cache holds it, whenever it was fetched; none when it holds none. Buys nothing.
	pub async fn held_keywords(&self, ask: &keywords::Ask) -> Result<Option<Value>, BuyError> {
		let cache: &dyn QueriesCache = &self.store;
		Ok(cache.get(Scheme::Gop, Key::of(&Ask::Keywords(ask.clone()).key().to_string())).await?.map(|s| s.answer))
	}

	/// `ask`, one unit of `item` on our account, charged to `by` at the buy.
	async fn ours(
		&self,
		ask: &Ask,
		item: Item,
		by: Wallet,
		fresh_since: Option<Timestamp>,
		label: &str,
		answer: impl Future<Output = Result<Value, BuyError>>,
	) -> Result<(Value, Option<i64>), BuyError> {
		let purse = Purse::Of(by);
		let bought = |key: Key| async move {
			let afforded = purse.afford(self, item, 1).await?;
			Ok(Bought {
				answer: self.renewing(key, answer).await??,
				billed: Billed {
					item,
					bill: Bill::Ours,
					account: None,
					units: 1,
				},
				afforded: Some(afforded),
			})
		};
		self.kept(ask, fresh_since, purse, label, bought).await
	}

	/// `ask`'s answer as the queries cache holds it, fetched since `fresh_since` (none: whenever); else
	/// `bought` under the claim on its key, kept, and charged to `purse` as `label`: with what was charged,
	/// none when it was held.
	async fn kept<F: Future<Output = Result<Bought, BuyError>>>(
		&self,
		ask: &Ask,
		fresh_since: Option<Timestamp>,
		purse: Purse<'_>,
		label: &str,
		bought: impl FnOnce(Key) -> F,
	) -> Result<(Value, Option<i64>), BuyError> {
		let cache: &dyn QueriesCache = &self.store;
		let request = ask.key().to_string();
		let key = Key::of(&request);
		//LOOP: until the answer is kept, or this one holds the claim to buy it
		loop {
			match cache.claim(Scheme::Gop, key, fresh_since).await? {
				Claim::Stored(kept) => return Ok((kept.answer, None)),
				Claim::Held { .. } => tokio::time::sleep(Duration::from_millis(500)).await,
				Claim::Granted { .. } => break,
			}
		}
		let Bought { answer, billed, afforded } = match bought(key).await {
			Ok(b) => b,
			Err(e) => {
				if let Err(r) = cache.release(Scheme::Gop, key).await {
					// the buy's error is the one to tell; the claim lapses with its lease anyway
					tracing::warn!(error = %r, "releasing a claim after a failed buy");
				}
				return Err(e);
			}
		};
		let units = u32::try_from(billed.units).expect("a buy spends a few units");
		let at = Timestamp::now();
		self.store
			.keep_query(Scheme::Gop, key, &answer.to_string(), &request, Some((billed, crate::store::usage::CONDUCTOR)), at)
			.await?
			.map_err(|r| eyre::eyre!("keeping {request}: {r}"))?;
		if let Some(node) = ask.node() {
			self.store.note_node(key, &node).await?;
		}
		if matches!(ask, Ask::Listing { .. }) {
			self.keep_places(&answer, at).await?;
		}
		let charged = match afforded {
			Some(a) => purse.charge(self, a, units, key, label).await?,
			None => 0,
		};
		Ok((answer, Some(charged)))
	}

	/// Each place a listing describes, kept as that place: one a listing described is not asked about again.
	async fn keep_places(&self, listed: &Value, at: Timestamp) -> eyre::Result<()> {
		let listed: Listed = serde_json::from_value(listed.clone()).wrap_err("a listing answered as no listing")?;
		for place in listed.places {
			let Listee::Place(p) = place else { continue };
			let request = AskKey::Place { id: p.id.clone() }.to_string();
			self.store
				.keep_query(Scheme::Gop, Key::of(&request), &serde_json::to_string(&p)?, &request, None, at)
				.await?
				.map_err(|r| eyre::eyre!("keeping {request}: {r}"))?;
		}
		Ok(())
	}

	/// `answer` awaited, the claim on `key` renewed while it is: an answer may take longer than a lease.
	async fn renewing<T, E>(&self, key: Key, answer: impl Future<Output = Result<T, E>>) -> eyre::Result<Result<T, E>> {
		tokio::pin!(answer);
		let mut renew = tokio::time::interval(LEASE.unsigned_abs() / 3);
		renew.tick().await; // the first is now, and the claim is fresh
		//LOOP: until the answer, renewing the claim on each tick
		loop {
			tokio::select! {
				a = &mut answer => return Ok(a),
				_ = renew.tick() => self.store.renew_query(Scheme::Gop, key, Timestamp::now()).await?,
			}
		}
	}
}
