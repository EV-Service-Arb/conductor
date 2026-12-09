//! The queries cache: what was paid for a query, the latest per query beside every older version,
//! and the claims of whoever is buying one (`sa_core::queries_cache`).

use std::collections::BTreeSet;

use eyre::WrapErr;
use gmaps_scan_core::{Node, PLACE, SEARCH_TEXT, grid::Bbox};
use jiff::Timestamp;
use sa_core::{
	queries_cache::{Claim, Key, LEASE, Put, Scheme, Stored, Version, gop},
	usage::Billed,
};

use super::{
	Store, from_db, to_db,
	usage::{self, CONDUCTOR, Use},
};
use crate::Refused;

impl Store {
	pub async fn cached_query(&self, scheme: Scheme, key: Key) -> eyre::Result<Option<Stored>> {
		let row: Option<(String, i64)> = sqlx::query_as("SELECT answer, fetched_at FROM queries_cache WHERE scheme = $1 AND key = $2")
			.bind(scheme.as_str())
			.bind(&key.0[..])
			.fetch_optional(self.pool())
			.await
			.wrap_err("reading an answer")?;
		row.map(stored).transpose()
	}

	/// The mask gop `key` is kept as asked with, noting `mask` and `node` as such the first time.
	pub async fn asked_from(&self, key: Key, mask: &str, node: &Node) -> eyre::Result<String> {
		let kept: Option<String> = sqlx::query_scalar("SELECT mask FROM queries_cache_nodes WHERE key = $1")
			.bind(&key.0[..])
			.fetch_optional(self.pool())
			.await
			.wrap_err("reading a node")?;
		if let Some(mask) = kept {
			return Ok(mask);
		}
		let mut tx = self.begin_write().await?;
		sqlx::query("INSERT INTO queries_cache_nodes (key, mask, lat, lng, node) VALUES ($1, $2, $3, $4, $5) ON CONFLICT (key) DO NOTHING")
			.bind(&key.0[..])
			.bind(mask)
			.bind(node.at[0])
			.bind(node.at[1])
			.bind(serde_json::to_string(node)?)
			.execute(&mut *tx)
			.await
			.wrap_err("noting a node")?;
		let mask: String = sqlx::query_scalar("SELECT mask FROM queries_cache_nodes WHERE key = $1")
			.bind(&key.0[..])
			.fetch_one(&mut *tx)
			.await
			.wrap_err("reading a node")?;
		tx.commit().await.wrap_err("noting a node")?;
		Ok(mask)
	}

	/// The mask and node gop `key` was first asked with, if it was noted.
	pub async fn noted(&self, key: Key) -> eyre::Result<Option<(String, Node)>> {
		let row: Option<(String, String)> = sqlx::query_as("SELECT mask, node FROM queries_cache_nodes WHERE key = $1")
			.bind(&key.0[..])
			.fetch_optional(self.pool())
			.await
			.wrap_err("reading a node")?;
		row.map(|(mask, n)| Ok((mask, serde_json::from_str(&n).wrap_err_with(|| format!("a node kept is not one: {n}"))?)))
			.transpose()
	}

	/// The nodes gop answers were asked from, inside `within`.
	pub async fn gop_nodes(&self, within: Bbox) -> eyre::Result<Vec<Node>> {
		let rows: Vec<String> = sqlx::query_scalar("SELECT DISTINCT node FROM queries_cache_nodes WHERE lat BETWEEN $1 AND $2 AND lng BETWEEN $3 AND $4")
			.bind(within.lat[0])
			.bind(within.lat[1])
			.bind(within.lon[0])
			.bind(within.lon[1])
			.fetch_all(self.pool())
			.await
			.wrap_err("reading nodes")?;
		rows.iter().map(|n| serde_json::from_str(n).wrap_err_with(|| format!("a node kept is not one: {n}"))).collect()
	}

	/// The answer, unless fetched before `fresh_since`; else the key for the caller to buy, unless
	/// another holds it.
	pub async fn claim_query(&self, scheme: Scheme, key: Key, fresh_since: Option<Timestamp>, now: Timestamp) -> eyre::Result<Claim> {
		let mut tx = self.begin_write().await?;
		let row: Option<(String, i64)> = sqlx::query_as("SELECT answer, fetched_at FROM queries_cache WHERE scheme = $1 AND key = $2")
			.bind(scheme.as_str())
			.bind(&key.0[..])
			.fetch_optional(&mut *tx)
			.await
			.wrap_err("reading an answer")?;
		if let Some(kept) = row.map(stored).transpose()?
			&& fresh_since.is_none_or(|since| kept.fetched_at >= since)
		{
			return Ok(Claim::Stored(kept));
		}
		let held: Option<i64> = sqlx::query_scalar("SELECT until FROM queries_cache_claims WHERE scheme = $1 AND key = $2 AND until > $3")
			.bind(scheme.as_str())
			.bind(&key.0[..])
			.bind(to_db(now))
			.fetch_optional(&mut *tx)
			.await
			.wrap_err("reading a claim")?;
		if let Some(until) = held {
			return Ok(Claim::Held { until: from_db(until)? });
		}
		let until = now + LEASE;
		sqlx::query("INSERT INTO queries_cache_claims (scheme, key, until) VALUES ($1, $2, $3) ON CONFLICT (scheme, key) DO UPDATE SET until = excluded.until")
			.bind(scheme.as_str())
			.bind(&key.0[..])
			.bind(to_db(until))
			.execute(&mut *tx)
			.await
			.wrap_err("claiming an answer")?;
		tx.commit().await.wrap_err("claiming an answer")?;
		Ok(Claim::Granted { until })
	}

	/// The claim on a key given up, whoever held it.
	pub async fn release_query(&self, scheme: Scheme, key: Key) -> eyre::Result<()> {
		sqlx::query("DELETE FROM queries_cache_claims WHERE scheme = $1 AND key = $2")
			.bind(scheme.as_str())
			.bind(&key.0[..])
			.execute(self.pool())
			.await
			.wrap_err("releasing a claim")?;
		Ok(())
	}

	/// Once, as a migration asks it (`queries_cache_rekey`): every gop answer that is neither a Places request
	/// nor kept under its ask already — a Maps pack or keyword data held under a key it once had — kept under
	/// the ask it answers in its neutral form, its history's versions with it (the old ones stay, append-only,
	/// read by nothing).
	pub(crate) async fn rekey(&self) -> eyre::Result<()> {
		let pending: bool = sqlx::query_scalar("SELECT count(*) > 0 FROM sqlite_schema WHERE name = 'queries_cache_rekey'")
			.fetch_one(self.pool())
			.await
			.wrap_err("reading whether a rekey is pending")?;
		if !pending {
			return Ok(());
		}
		// a Places request, or one kept under its ask already (gmaps_scan_core's `Ask::url`)
		let kept = [format!("{SEARCH_TEXT}\n"), PLACE.to_owned(), "pack\n".to_owned(), "keywords\n".to_owned()];
		let rekey = |request: &str, answer: &str| -> eyre::Result<(Key, String, String)> {
			let (url, body) = request.split_once('\n').ok_or_else(|| eyre::eyre!("a gop request with no body: {request}"))?;
			let answer: serde_json::Value = serde_json::from_str(answer)?;
			let (ask, answer) = match gmaps_scan_pack::rekeyed(url, body, &answer)? {
				Some((at, a)) => (gmaps_scan_core::Ask::Pack(at), a),
				None => match gmaps_scan_keywords::rekeyed(url, body, &answer)? {
					Some((k, a)) => (gmaps_scan_core::Ask::Keywords(k), a),
					None => eyre::bail!("gop {url} {body} is neither a Places request, a Maps pack nor keyword data"),
				},
			};
			let request = gop(&ask.url(), &ask.body());
			Ok((Key::of(&request), request, answer.to_string()))
		};
		let versions: Vec<(String, String, i64)> =
			sqlx::query_as("SELECT request, answer, fetched_at FROM queries_history WHERE scheme = 'gop' AND request NOT LIKE $1 || '%' AND request NOT LIKE $2 || '%' AND request NOT LIKE $3 || '%' AND request NOT LIKE $4 || '%'")
				.bind(&kept[0])
				.bind(&kept[1])
				.bind(&kept[2])
				.bind(&kept[3])
				.fetch_all(&self.history)
				.await
				.wrap_err("reading the history's legacy answers")?;
		for (request, answer, at) in versions {
			let (key, request, answer) = rekey(&request, &answer)?;
			// a rekey a crash cut short is run again, and meets the versions it wrote
			sqlx::query("INSERT OR IGNORE INTO queries_history (scheme, key, fetched_at, answer, request) VALUES ('gop', $1, $2, $3, $4)")
				.bind(&key.0[..])
				.bind(at)
				.bind(&answer)
				.bind(&request)
				.execute(&self.history)
				.await
				.wrap_err("keeping a rekeyed version")?;
		}
		let mut tx = self.begin_write().await?;
		let latest: Vec<(Vec<u8>, String, String, i64)> =
			sqlx::query_as("SELECT key, request, answer, fetched_at FROM queries_cache WHERE scheme = 'gop' AND request NOT LIKE $1 || '%' AND request NOT LIKE $2 || '%' AND request NOT LIKE $3 || '%' AND request NOT LIKE $4 || '%'")
				.bind(&kept[0])
				.bind(&kept[1])
				.bind(&kept[2])
				.bind(&kept[3])
				.fetch_all(&mut *tx)
				.await
				.wrap_err("reading the legacy answers")?;
		for (old, request, answer, at) in latest {
			let (key, request, answer) = rekey(&request, &answer)?;
			sqlx::query("DELETE FROM queries_cache WHERE scheme = 'gop' AND key = $1").bind(&old).execute(&mut *tx).await?;
			sqlx::query("INSERT INTO queries_cache (scheme, key, answer, request, fetched_at) VALUES ('gop', $1, $2, $3, $4)")
				.bind(&key.0[..])
				.bind(&answer)
				.bind(&request)
				.bind(at)
				.execute(&mut *tx)
				.await
				.wrap_err("keeping a rekeyed answer")?;
		}
		sqlx::query("DROP TABLE queries_cache_rekey").execute(&mut *tx).await?;
		tx.commit().await.wrap_err("committing the rekey")
	}

	/// The claim on `key` held a lease more from `now`: its holder is still buying.
	pub async fn renew_query(&self, scheme: Scheme, key: Key, now: Timestamp) -> eyre::Result<()> {
		let renewed = sqlx::query("UPDATE queries_cache_claims SET until = $3 WHERE scheme = $1 AND key = $2")
			.bind(scheme.as_str())
			.bind(&key.0[..])
			.bind(to_db(now + LEASE))
			.execute(self.pool())
			.await
			.wrap_err("renewing a claim")?
			.rows_affected();
		eyre::ensure!(renewed == 1, "the claim on {key} is gone while its holder buys");
		Ok(())
	}

	/// A version of an answer arrives: the latest stays in `queries_cache`, every other in the
	/// history, none is dropped; any claim on the key ends. `bought`, it is counted as `source`'s use
	/// in the same write. Refused unless `key` is `request`'s SHA-256.
	pub async fn keep_query(&self, scheme: Scheme, key: Key, answer: &str, request: &str, bought: Option<(Billed, &str)>, fetched_at: Timestamp) -> eyre::Result<Result<(), Refused>> {
		if Key::of(request) != key {
			return Ok(Err(Refused::Invalid("the key is not the SHA-256 of the request".to_owned())));
		}
		// Held to the end: a version reaches the history before the row it leaves changes, and no other keep moves that row meanwhile.
		let mut tx = self.begin_write().await?;
		if let Some((Billed { item, bill, account }, source)) = bought {
			let used = Use {
				at: fetched_at,
				item,
				units: 1,
				bill,
				account,
				source: source.to_owned(),
				user: None,
				key: None,
			};
			usage::record(&mut tx, &used).await?;
		}
		let kept: Option<(String, i64)> = sqlx::query_as("SELECT answer, fetched_at FROM queries_cache WHERE scheme = $1 AND key = $2")
			.bind(scheme.as_str())
			.bind(&key.0[..])
			.fetch_optional(&mut *tx)
			.await
			.wrap_err("reading an answer")?;
		let at = to_db(fetched_at);
		match kept {
			None => {
				sqlx::query("INSERT INTO queries_cache (scheme, key, answer, request, fetched_at) VALUES ($1, $2, $3, $4, $5)")
					.bind(scheme.as_str())
					.bind(&key.0[..])
					.bind(answer)
					.bind(request)
					.bind(at)
					.execute(&mut *tx)
					.await
					.wrap_err("keeping an answer")?;
			}
			Some((_, was)) if was == at => {}
			Some((_, was)) if at < was => self.keep_version(scheme, key, answer, request, at).await?,
			Some((was_answer, was)) => {
				self.keep_version(scheme, key, &was_answer, request, was).await?; // the row's request is this one: its key is the digest of both
				sqlx::query("UPDATE queries_cache SET answer = $3, request = $4, fetched_at = $5 WHERE scheme = $1 AND key = $2")
					.bind(scheme.as_str())
					.bind(&key.0[..])
					.bind(answer)
					.bind(request)
					.bind(at)
					.execute(&mut *tx)
					.await
					.wrap_err("keeping an answer")?;
			}
		}
		sqlx::query("DELETE FROM queries_cache_claims WHERE scheme = $1 AND key = $2")
			.bind(scheme.as_str())
			.bind(&key.0[..])
			.execute(&mut *tx)
			.await
			.wrap_err("ending a claim")?;
		tx.commit().await.wrap_err("keeping an answer")?;
		Ok(Ok(()))
	}

	/// Committed on its own: kept already, it is let be.
	async fn keep_version(&self, scheme: Scheme, key: Key, answer: &str, request: &str, at: i64) -> eyre::Result<()> {
		sqlx::query("INSERT INTO queries_history (scheme, key, fetched_at, answer, request) VALUES ($1, $2, $3, $4, $5) ON CONFLICT DO NOTHING")
			.bind(scheme.as_str())
			.bind(&key.0[..])
			.bind(at)
			.bind(answer)
			.bind(request)
			.execute(&self.history)
			.await
			.wrap_err("keeping a version of an answer")?;
		Ok(())
	}

	/// Every version of every answer held, the latest and the history's.
	pub async fn queries_index(&self) -> eyre::Result<BTreeSet<(Scheme, Key, Timestamp)>> {
		// The latest first: a row a keep moves meanwhile is in the history by the time it is read.
		let latest: Vec<(String, Vec<u8>, i64)> = sqlx::query_as("SELECT scheme, key, fetched_at FROM queries_cache")
			.fetch_all(self.pool())
			.await
			.wrap_err("reading the answers' index")?;
		let history: Vec<(String, Vec<u8>, i64)> = sqlx::query_as("SELECT scheme, key, fetched_at FROM queries_history")
			.fetch_all(&self.history)
			.await
			.wrap_err("reading the history's index")?;
		latest
			.into_iter()
			.chain(history)
			.map(|(scheme, key, at)| Ok((parse_scheme(&scheme)?, from_key(key)?, from_db(at)?)))
			.collect()
	}

	/// Every version of every answer of `scheme` held, the latest's and the history's.
	pub async fn query_versions(&self, scheme: Scheme) -> eyre::Result<Vec<Version>> {
		// The latest first, as in the index.
		let latest: Vec<(Vec<u8>, String, String, i64)> = sqlx::query_as("SELECT key, request, answer, fetched_at FROM queries_cache WHERE scheme = $1")
			.bind(scheme.as_str())
			.fetch_all(self.pool())
			.await
			.wrap_err("reading the answers")?;
		let history: Vec<(Vec<u8>, String, String, i64)> = sqlx::query_as("SELECT key, request, answer, fetched_at FROM queries_history WHERE scheme = $1")
			.bind(scheme.as_str())
			.fetch_all(&self.history)
			.await
			.wrap_err("reading the history")?;
		latest
			.into_iter()
			.chain(history)
			.map(|(key, request, answer, at)| {
				Ok(Version {
					scheme,
					key: from_key(key)?,
					request,
					answer: serde_json::from_str(&answer).wrap_err("a kept answer is not JSON")?,
					fetched_at: from_db(at)?,
				})
			})
			.collect()
	}

	/// The version of `key`'s answer fetched at `fetched_at`, the latest's or the history's.
	pub async fn query_version(&self, scheme: Scheme, key: Key, fetched_at: Timestamp) -> eyre::Result<Option<Version>> {
		// The latest first, as in the index.
		let latest: Option<(String, String)> = sqlx::query_as("SELECT answer, request FROM queries_cache WHERE scheme = $1 AND key = $2 AND fetched_at = $3")
			.bind(scheme.as_str())
			.bind(&key.0[..])
			.bind(to_db(fetched_at))
			.fetch_optional(self.pool())
			.await
			.wrap_err("reading an answer")?;
		let row = match latest {
			Some(row) => Some(row),
			None => sqlx::query_as("SELECT answer, request FROM queries_history WHERE scheme = $1 AND key = $2 AND fetched_at = $3")
				.bind(scheme.as_str())
				.bind(&key.0[..])
				.bind(to_db(fetched_at))
				.fetch_optional(&self.history)
				.await
				.wrap_err("reading a version of an answer")?,
		};
		row.map(|(answer, request)| {
			Ok(Version {
				scheme,
				key,
				request,
				answer: serde_json::from_str(&answer).wrap_err("a kept answer is not JSON")?,
				fetched_at,
			})
		})
		.transpose()
	}
}

fn parse_scheme(s: &str) -> eyre::Result<Scheme> {
	s.parse().map_err(|e: sa_wire::Invalid| eyre::eyre!(e.0))
}

fn from_key(key: Vec<u8>) -> eyre::Result<Key> {
	Ok(Key(key.try_into().map_err(|_| eyre::eyre!("a stored key is not 32 bytes"))?))
}

fn stored((answer, fetched_at): (String, i64)) -> eyre::Result<Stored> {
	Ok(Stored {
		answer: serde_json::from_str(&answer).wrap_err("a kept answer is not JSON")?,
		fetched_at: from_db(fetched_at)?,
	})
}

impl sa_places::QueriesCache for Store {
	fn get(&self, scheme: Scheme, key: Key) -> sa_places::Pending<'_, Option<Stored>> {
		Box::pin(async move { self.cached_query(scheme, key).await.map_err(store_error) })
	}

	fn claim(&self, scheme: Scheme, key: Key, fresh_since: Option<Timestamp>) -> sa_places::Pending<'_, Claim> {
		Box::pin(async move { self.claim_query(scheme, key, fresh_since, Timestamp::now()).await.map_err(store_error) })
	}

	fn put(&self, scheme: Scheme, key: Key, put: Put) -> sa_places::Pending<'_, ()> {
		Box::pin(async move {
			self.keep_query(scheme, key, &put.answer.to_string(), &put.request, put.bought.map(|b| (b, CONDUCTOR)), Timestamp::now())
				.await
				.map_err(store_error)?
				.map_err(|refused| sa_places::Error::QueriesCache(refused.to_string()))
		})
	}

	fn release(&self, scheme: Scheme, key: Key) -> sa_places::Pending<'_, ()> {
		Box::pin(async move { self.release_query(scheme, key).await.map_err(store_error) })
	}
}

fn store_error(e: eyre::Report) -> sa_places::Error {
	sa_places::Error::QueriesCache(format!("{e:#}"))
}
