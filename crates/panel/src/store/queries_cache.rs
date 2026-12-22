//! The queries cache: what was paid for a query, the latest per query beside every older version,
//! and the claims of whoever is buying one (`sa_core::queries_cache`).

use std::collections::BTreeSet;

use eyre::WrapErr;
use gmaps_scan_core::{Node, grid::Bbox};
use jiff::Timestamp;
use sa_core::{
	queries_cache::{Claim, Key, LEASE, Put, Scheme, Stored, Version},
	usage::Billed,
};

use super::{
	Store, from_db, to_db,
	usage::{self, CONDUCTOR, Use},
};
use crate::Refused;

/// A version as it goes between two conductors, a gop one with the node it was first asked from.
#[derive(serde::Deserialize, serde::Serialize)]
struct Line {
	#[serde(flatten)]
	version: Version,
	asked_from: Option<Node>,
}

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

	/// The node gop `key`'s listing was first asked from, noted beside it once.
	pub async fn note_node(&self, key: Key, node: &Node) -> eyre::Result<()> {
		sqlx::query("INSERT INTO queries_cache_nodes (key, lat, lng, node) VALUES ($1, $2, $3, $4) ON CONFLICT (key) DO NOTHING")
			.bind(&key.0[..])
			.bind(node.at[0])
			.bind(node.at[1])
			.bind(serde_json::to_string(node)?)
			.execute(self.pool())
			.await
			.wrap_err("noting a node")?;
		Ok(())
	}

	/// The node gop `key`'s listing was first asked from, if it was noted.
	pub async fn noted(&self, key: Key) -> eyre::Result<Option<Node>> {
		let node: Option<String> = sqlx::query_scalar("SELECT node FROM queries_cache_nodes WHERE key = $1")
			.bind(&key.0[..])
			.fetch_optional(self.pool())
			.await
			.wrap_err("reading a node")?;
		node.map(|n| serde_json::from_str(&n).wrap_err_with(|| format!("a node kept is not one: {n}"))).transpose()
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

	//@codestyle::skip(swappable-args)
	/// A version of an answer arrives: the latest stays in `queries_cache`, every other in the
	/// history, none is dropped; any claim on the key ends. `bought`, it is counted as `source`'s use
	/// in the same write. Refused unless `key` is `request`'s SHA-256.
	pub async fn keep_query(&self, scheme: Scheme, key: Key, answer: &str, request: &str, bought: Option<(Billed, &str)>, fetched_at: Timestamp) -> eyre::Result<Result<(), Refused>> {
		if Key::of(request) != key {
			return Ok(Err(Refused::Invalid("the key is not the SHA-256 of the request".to_owned())));
		}
		// Held to the end: a version reaches the history before the row it leaves changes, and no other keep moves that row meanwhile.
		let mut tx = self.begin_write().await?;
		if let Some((Billed { item, bill, account, units }, source)) = bought {
			let used = Use {
				at: fetched_at,
				item,
				units,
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

	//@codestyle::skip(swappable-args)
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

	/// [`Self::queries_index`], a JSON line `[scheme, key, fetched_at]` each: what another conductor exports against.
	pub async fn queries_index_lines(&self) -> eyre::Result<Vec<u8>> {
		let mut out = Vec::new();
		for held in self.queries_index().await? {
			serde_json::to_writer(&mut out, &held)?;
			out.push(b'\n');
		}
		Ok(out)
	}

	/// Versions held that the index `except` lacks, a JSON line each.
	pub async fn queries_lacking(&self, except: &[u8]) -> eyre::Result<Vec<u8>> {
		let mut lacking = self.queries_index().await?;
		for (n, line) in except.split(|b| *b == b'\n').enumerate().filter(|(_, l)| !l.is_empty()) {
			let held: (Scheme, Key, Timestamp) = serde_json::from_slice(line).wrap_err_with(|| format!("the index's line {}", n + 1))?;
			lacking.remove(&held);
		}
		let mut out = Vec::new();
		for (scheme, key, at) in lacking {
			let version = self
				.query_version(scheme, key, at)
				.await?
				.ok_or_else(|| eyre::eyre!("{scheme} {key} as of {at}: indexed, then gone"))?;
			let asked_from = match scheme {
				Scheme::Gop => self.noted(key).await?,
				Scheme::Places => None,
			};
			serde_json::to_writer(&mut out, &Line { version, asked_from })?;
			out.push(b'\n');
		}
		Ok(out)
	}

	/// [`Self::queries_lacking`]'s lines, each kept as of its own `fetched_at` and its node noted: how many.
	pub async fn queries_take(&self, lines: &[u8]) -> eyre::Result<usize> {
		let mut kept = 0;
		for (n, line) in lines.split(|b| *b == b'\n').enumerate().filter(|(_, l)| !l.is_empty()) {
			let Line { version: v, asked_from } = serde_json::from_slice(line).wrap_err_with(|| format!("line {}", n + 1))?;
			self.keep_query(v.scheme, v.key, &v.answer.to_string(), &v.request, None, v.fetched_at)
				.await?
				.wrap_err_with(|| format!("line {}: {} {}", n + 1, v.scheme, v.key))?;
			if let Some(node) = asked_from {
				self.note_node(v.key, &node).await?;
			}
			kept += 1;
		}
		Ok(kept)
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

	/// Every version of `key`'s answer fetched in `within`, the latest's and the history's, oldest first.
	pub(crate) async fn query_versions_of(&self, scheme: Scheme, key: Key, within: std::ops::Range<Timestamp>) -> eyre::Result<Vec<Stored>> {
		let (from, to) = (to_db(within.start), to_db(within.end));
		let latest: Vec<(String, i64)> = sqlx::query_as("SELECT answer, fetched_at FROM queries_cache WHERE scheme = $1 AND key = $2 AND fetched_at >= $3 AND fetched_at < $4")
			.bind(scheme.as_str())
			.bind(&key.0[..])
			.bind(from)
			.bind(to)
			.fetch_all(self.pool())
			.await
			.wrap_err("reading an answer")?;
		let history: Vec<(String, i64)> = sqlx::query_as("SELECT answer, fetched_at FROM queries_history WHERE scheme = $1 AND key = $2 AND fetched_at >= $3 AND fetched_at < $4")
			.bind(scheme.as_str())
			.bind(&key.0[..])
			.bind(from)
			.bind(to)
			.fetch_all(&self.history)
			.await
			.wrap_err("reading versions of an answer")?;
		let mut out: Vec<Stored> = history.into_iter().chain(latest).map(stored).collect::<eyre::Result<_>>()?;
		out.sort_by_key(|s| s.fetched_at);
		Ok(out)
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
