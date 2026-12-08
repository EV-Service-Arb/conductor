//! DataForSEO, which sells a rank scan of the Maps pack its SERPs. The conductor's own account (its
//! login and password are config), charged to the scan's person per SERP at `dataforseo.maps_serp`.

use eyre::WrapErr;
use jiff::Timestamp;
use sa_core::{
	queries_cache::{Claim, Key, Put, Scheme, gop},
	usage::{Bill, Billed},
};
use sa_places::QueriesCache;
use sa_wire::prices::{DataForSeoTask, Item};
use serde_json::Value;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
	Panel,
	store::tokens::{self as ledger, Charged, Entry, Kind},
};

/// The ledger's name for what DataForSEO charges.
const DATAFORSEO: &str = "dataforseo";

/// DataForSEO's API at `origin`: `https://api.dataforseo.com`, or its sandbox, which answers alike with
/// made-up places and bills nothing.
#[derive(Debug)]
pub struct DataForSeo {
	pub(crate) http: reqwest::Client,
	pub(crate) origin: String,
	/// `Basic …`.
	pub(crate) auth: Zeroizing<String>,
}

impl DataForSeo {
	pub fn try_new(origin: &str, login: &str, password: &str) -> eyre::Result<Self> {
		use base64::Engine;
		Ok(Self {
			http: reqwest::Client::builder().timeout(std::time::Duration::from_secs(120)).build()?,
			origin: origin.trim_end_matches('/').to_owned(),
			auth: Zeroizing::new(format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{login}:{password}")))),
		})
	}

	/// `url` (DataForSEO's own) asked at this origin.
	pub(crate) fn at(&self, url: &str) -> String {
		let path = url.strip_prefix("https://api.dataforseo.com").expect("a scan asks DataForSEO's API alone");
		format!("{}{path}", self.origin)
	}
}

/// Why a SERP was not bought.
#[derive(Debug, thiserror::Error)]
pub enum SerpError {
	/// The person's balance does not cover it.
	#[error("{0}")]
	Unpaid(String),
	/// DataForSEO refused this one task, and billed nothing for it.
	#[error("DataForSEO refused it: {0}")]
	Refused(String),
	/// The account, the request or the store failed: no SERP is bought until that is fixed.
	#[error(transparent)]
	Failed(#[from] eyre::Report),
}

impl Panel {
	/// DataForSEO's answer to `body` at `url` (its own URL), as the queries cache holds it, fetched since
	/// `since` (none: whenever); else bought on the conductor's account, kept, and charged to `by` at
	/// `task`'s price, said as `label`: with that price, none when it was held.
	#[expect(clippy::too_many_arguments, reason = "each is the purchase's")]
	pub async fn dataforseo(&self, dfs: &DataForSeo, by: Uuid, task: DataForSeoTask, url: &str, body: &str, since: Option<Timestamp>, label: &str) -> Result<(Value, Option<i64>), SerpError> {
		let cache: &dyn QueriesCache = &self.store;
		let failed = |e: sa_places::Error| SerpError::Failed(eyre::eyre!(e));
		let key = Key::of(&gop(url, body));
		//LOOP: until the answer is kept, or this one holds the claim to buy it
		loop {
			match cache.claim(Scheme::Gop, key, since).await.map_err(failed)? {
				Claim::Stored(kept) => return Ok((kept.answer, None)),
				Claim::Held { .. } => tokio::time::sleep(std::time::Duration::from_millis(500)).await,
				Claim::Granted { .. } => break,
			}
		}
		let item = Item::from(task);
		let bought = async {
			let mut tx = self.store.begin_write().await?;
			let rate = ledger::rate(&mut tx, item).await?;
			let balance = ledger::renewed(&mut tx, by, Timestamp::now(), &self.renewal).await?;
			tx.commit().await.wrap_err("committing a renewal")?;
			if balance < rate.price() {
				return Err(SerpError::Unpaid(format!("{} costs {} tokens, and you hold {balance}: ask for tokens", item.title(), rate.price())));
			}
			Ok((asked(dfs, url, body).await?, rate))
		}
		.await;
		let (answer, rate) = match bought {
			Ok(b) => b,
			Err(e) => {
				if let Err(r) = cache.release(Scheme::Gop, key).await {
					// the buy's error is the one to tell; the claim lapses with its lease anyway
					tracing::warn!(error = %r, "releasing a DataForSEO claim after a failed buy");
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
					request: gop(url, body),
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
					service: DATAFORSEO.to_owned(),
					key: key.to_string(),
					label: Some(label.to_owned()),
				}),
				cost: Some(rate.cost_of(item, 1)),
				by: None,
				note: None,
			};
			let mut tx = self.store.begin_write().await?;
			ledger::append(&mut tx, by, &entry).await?;
			tx.commit().await.wrap_err("committing a DataForSEO charge")?;
		}
		Ok((answer, Some(price)))
	}
}

/// DataForSEO's answer to its one task, once it and the request were both answered.
async fn asked(dfs: &DataForSeo, url: &str, body: &str) -> Result<Value, SerpError> {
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
	tracing::info!(url, %status, "DataForSEO asked");
	let answer: Value = serde_json::from_str(&text).wrap_err_with(|| format!("DataForSEO answered {status} with non-JSON: {text}"))?;
	let said = |v: &Value| format!("{} {}", v["status_code"], v["status_message"].as_str().unwrap_or_default());
	if !status.is_success() || answer["status_code"] != 20000 {
		return Err(SerpError::Failed(eyre::eyre!("DataForSEO refused the request: {status} {}", said(&answer))));
	}
	// seen live: 20000, tasks_count 1, `tasks: []`, nothing billed; that cell is asked again on a resume
	if answer["tasks"].as_array().is_none_or(Vec::is_empty) {
		return Err(SerpError::Refused(format!("DataForSEO answered with no task ({} asked), billing nothing", answer["tasks_count"])));
	}
	let task = &answer["tasks"][0];
	if task["status_code"] != 20000 {
		return Err(SerpError::Refused(said(task)));
	}
	Ok(answer)
}
