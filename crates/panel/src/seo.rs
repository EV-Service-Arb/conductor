//! What Places does not give — the Maps pack at a rank scan's point, keywords' ideas and volumes —
//! answered by whatever this conductor's settings attached (gmaps_scan_seo), through the queries cache,
//! each charged to the person at its item once kept.

use std::time::Duration;

use eyre::WrapErr;
use gmaps_scan_core::{Ask, seo};
use gmaps_scan_seo::{Refused, Seo};
use jiff::Timestamp;
use sa_core::{
	queries_cache::{Claim, Key, LEASE, Put, Scheme, gop},
	usage::{Bill, Billed},
};
use sa_places::QueriesCache;
use sa_wire::prices::{Item, SeoAsk};
use serde_json::Value;
use uuid::Uuid;

use crate::{
	Panel,
	store::tokens::{self as ledger, Charged, Entry, Kind},
};

/// The ledger's name for what it charges.
const SEO: &str = "seo";

/// Why an ask was not answered.
#[derive(Debug, thiserror::Error)]
pub enum SeoError {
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

impl From<Refused> for SeoError {
	fn from(r: Refused) -> Self {
		match r {
			Refused::Ask(why) => Self::Refused(why),
			Refused::Run(why) => Self::Failed(eyre::eyre!(why)),
		}
	}
}

/// The item `ask` is bought as.
fn item(ask: &seo::Ask) -> Item {
	Item::from(match ask {
		seo::Ask::MapsPack { .. } => SeoAsk::MapsPack,
		seo::Ask::KeywordIdeas(_) => SeoAsk::KeywordIdeas,
		seo::Ask::KeywordVolumes(_) => SeoAsk::KeywordVolumes,
	})
}

impl Panel {
	/// `ask`'s answer as the queries cache holds it, fetched since `since` (none: whenever); else answered
	/// by `seo`, kept, and charged to `by` at its item, said as `label`: with that price, none when it was held.
	pub async fn seo(&self, seo: &Seo, by: Uuid, ask: &seo::Ask, since: Option<Timestamp>, label: &str) -> Result<(Value, Option<i64>), SeoError> {
		let cache: &dyn QueriesCache = &self.store;
		let failed = |e: sa_places::Error| SeoError::Failed(eyre::eyre!(e));
		let keyed = Ask::Seo(ask.clone());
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
		let item = item(ask);
		let bought = async {
			let mut tx = self.store.begin_write().await?;
			let rate = ledger::rate(&mut tx, item).await?;
			let balance = ledger::renewed(&mut tx, by, Timestamp::now(), &self.renewal).await?;
			tx.commit().await.wrap_err("committing a renewal")?;
			if balance < rate.price() {
				return Err(SeoError::Unpaid(format!("{} costs {} tokens, and you hold {balance}: ask for tokens", item.title(), rate.price())));
			}
			Ok((self.answered(seo, ask, key).await?, rate))
		}
		.await;
		let (answer, rate) = match bought {
			Ok(b) => b,
			Err(e) => {
				if let Err(r) = cache.release(Scheme::Gop, key).await {
					// the buy's error is the one to tell; the claim lapses with its lease anyway
					tracing::warn!(error = %r, "releasing an SEO claim after a failed buy");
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
					bought: Some(Billed { item, bill: Bill::Ours, account: None }),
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
					service: SEO.to_owned(),
					key: key.to_string(),
					label: Some(label.to_owned()),
				}),
				cost: Some(rate.cost_of(item, 1)),
				by: None,
				note: None,
			};
			let mut tx = self.store.begin_write().await?;
			ledger::append(&mut tx, by, &entry).await?;
			tx.commit().await.wrap_err("committing an SEO charge")?;
		}
		Ok((answer, Some(price)))
	}

	/// `ask` answered by `seo`, its claim on `key` renewed while it is: an answer may take longer than a lease.
	async fn answered(&self, seo: &Seo, ask: &seo::Ask, key: Key) -> Result<Value, SeoError> {
		let answer = seo.answer(ask);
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
