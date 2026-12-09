//! The Maps pack at a scan's point, and keyword data, answered by whatever this
//! conductor's settings attached (gmaps_scan_pack, gmaps_scan_keywords), through the queries cache, each
//! charged to the person at its item once kept.

use std::time::Duration;

use eyre::WrapErr;
use gmaps_scan_core::{Ask, keywords, pack::PackAt};
use gmaps_scan_keywords::Keywords;
use gmaps_scan_pack::Packs;
use jiff::Timestamp;
use sa_core::{
	queries_cache::{Claim, Key, LEASE, Put, Scheme, gop},
	usage::{Bill, Billed},
};
use sa_places::QueriesCache;
use sa_wire::prices::{Item, KeywordsAsk, MapsAsk};
use serde_json::Value;
use uuid::Uuid;

use crate::{
	Panel,
	store::tokens::{self as ledger, Charged, Entry, Kind},
};


/// Why an ask was not answered.
#[derive(Debug, thiserror::Error)]
pub enum BuyError {
	/// The person's balance does not cover it.
	#[error("{0}")]
	Unpaid(String),
	/// This ask alone was refused, and billed nothing.
	#[error("{0}")]
	Refused(String),
	/// What answers, or the store, failed: nothing more is asked until that is fixed.
	#[error(transparent)]
	Failed(#[from] eyre::Report),
}

impl From<gmaps_scan_pack::Refused> for BuyError {
	fn from(r: gmaps_scan_pack::Refused) -> Self {
		match r {
			gmaps_scan_pack::Refused::Ask(why) => Self::Refused(why),
			gmaps_scan_pack::Refused::Run(why) => Self::Failed(eyre::eyre!(why)),
		}
	}
}

impl From<gmaps_scan_keywords::Refused> for BuyError {
	fn from(r: gmaps_scan_keywords::Refused) -> Self {
		match r {
			gmaps_scan_keywords::Refused::Ask(why) => Self::Refused(why),
			gmaps_scan_keywords::Refused::Run(why) => Self::Failed(eyre::eyre!(why)),
		}
	}
}

impl Panel {
	/// The Maps pack `at` asks, as the queries cache holds it fetched since `since`; else answered by `packs`,
	/// kept, and charged to `by` at its item, said as `label`: with that price, none when it was held.
	pub async fn pack(&self, packs: &Packs, by: Uuid, at: &PackAt, since: Timestamp, label: &str) -> Result<(Value, Option<i64>), BuyError> {
		let answer = async { Ok(serde_json::to_value(packs.answer(at).await?).expect("a pack serialises")) };
		self.bought(Ask::Pack(at.clone()), MapsAsk::Pack.into(), by, Some(since), label, answer).await
	}

	/// `ask` as the queries cache holds it, whenever it was fetched; else answered by `keywords`, kept, and
	/// charged to `by` at its item, said as `label`: with that price, none when it was held.
	pub async fn keywords(&self, keywords: &Keywords, by: Uuid, ask: &keywords::Ask, label: &str) -> Result<(Value, Option<i64>), BuyError> {
		let item = match ask {
			keywords::Ask::Ideas(_) => KeywordsAsk::Ideas,
			keywords::Ask::Volumes(_) => KeywordsAsk::Volumes,
		};
		let answer = async { Ok(serde_json::to_value(keywords.answer(ask).await?).expect("keywords serialise")) };
		self.bought(Ask::Keywords(ask.clone()), item.into(), by, None, label, answer).await
	}

	/// `keyed`'s answer as the queries cache holds it, fetched since `since` (none: whenever); else `answer`,
	/// kept and charged at `item`.
	async fn bought(&self, keyed: Ask, item: Item, by: Uuid, since: Option<Timestamp>, label: &str, answer: impl Future<Output = Result<Value, BuyError>>) -> Result<(Value, Option<i64>), BuyError> {
		let cache: &dyn QueriesCache = &self.store;
		let failed = |e: sa_places::Error| BuyError::Failed(eyre::eyre!(e));
		let request = gop(&keyed.url(), &keyed.body());
		let key = Key::of(&request);
		//LOOP: until the answer is kept, or this one holds the claim to buy it
		loop {
			match cache.claim(Scheme::Gop, key, since).await.map_err(failed)? {
				Claim::Stored(kept) => return Ok((kept.answer, None)),
				Claim::Held { .. } => tokio::time::sleep(Duration::from_millis(500)).await,
				Claim::Granted { .. } => break,
			}
		}
		let bought = async {
			let mut tx = self.store.begin_write().await?;
			let rate = ledger::rate(&mut tx, item).await?;
			let balance = ledger::renewed(&mut tx, by, Timestamp::now(), &self.renewal).await?;
			tx.commit().await.wrap_err("committing a renewal")?;
			if balance < rate.price() {
				return Err(BuyError::Unpaid(format!(
					"{} costs {} tokens, and you hold {balance}: ask for tokens",
					item.title(),
					rate.price()
				)));
			}
			Ok((self.renewing(key, answer).await?, rate))
		}
		.await;
		let (answer, rate) = match bought {
			Ok(b) => b,
			Err(e) => {
				if let Err(r) = cache.release(Scheme::Gop, key).await {
					// the buy's error is the one to tell; the claim lapses with its lease anyway
					tracing::warn!(error = %r, "releasing a claim after a failed buy");
				}
				return Err(e);
			}
		};
		cache
			.put(
				Scheme::Gop,
				key,
				Put {
					answer: answer.clone(),
					request,
					bought: Some(Billed {
						item,
						bill: Bill::Ours,
						account: None,
					}),
				},
			)
			.await
			.map_err(failed)?;
		let price = rate.price();
		if price > 0 {
			let entry = Entry {
				at: Timestamp::now(),
				delta: -price,
				kind: Kind::Charge,
				charged: Some(Charged {
					service: item.tool().to_owned(),
					key: key.to_string(),
					label: Some(label.to_owned()),
				}),
				cost: Some(rate.cost_of(item, 1)),
				by: None,
				note: None,
			};
			let mut tx = self.store.begin_write().await?;
			ledger::append(&mut tx, by, &entry).await?;
			tx.commit().await.wrap_err("committing a charge")?;
		}
		Ok((answer, Some(price)))
	}

	/// `answer` awaited, the claim on `key` renewed while it is: an answer may take longer than a lease.
	async fn renewing(&self, key: Key, answer: impl Future<Output = Result<Value, BuyError>>) -> Result<Value, BuyError> {
		tokio::pin!(answer);
		let mut renew = tokio::time::interval(LEASE.unsigned_abs() / 3);
		renew.tick().await; // the first is now, and the claim is fresh
		//LOOP: until the answer, renewing the claim on each tick
		loop {
			tokio::select! {
				a = &mut answer => return Ok(a?),
				_ = renew.tick() => self.store.renew_query(Scheme::Gop, key, Timestamp::now()).await?,
			}
		}
	}
}
