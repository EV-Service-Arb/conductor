//! Once, as a migration asks it (`queries_cache_neutral`, `…_listings.up.sql`): what was held and stored
//! before an ask was provider-neutral, re-expressed as one.
//!
//! ```text
//! queries_cache_legacy, queries_history_legacy (moved aside by the migrations, kept)
//!   a Places search's first page + the pages chained to it by token ─▶ one Listing, at the depth read, in the
//!                                       language of the country of the area or scan whose point it was asked from
//!   a Places details request ─▶ a Place          a pack's or keyword data's ─▶ its ask
//!   anything else, or a point in no frame or in two countries' ─▶ `unread`, its why, never guessed
//!   each version kept under its Key's text, as a keep does; a listing's node beside it
//! rank scans' and schedules' setups ─▶ the Setup they are now (Places → Listing, the language onto the
//!   setup), their ids again
//! ```
// shortcut: exists for one migration, out once no database holds a legacy row

use std::collections::HashMap;

use eyre::{WrapErr, bail, ensure, eyre};
use gmaps_scan_core::{Country, Key as AskKey, scan::Setup};
use sa_core::queries_cache::{Key, Scheme};
use serde_json::Value;

use super::{Store, from_db};

const SEARCH: &str = "https://places.googleapis.com/v1/places:searchText";
const DETAILS: &str = "https://places.googleapis.com/v1/places/";

/// Where a legacy version lies.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum From {
	Latest,
	History,
}

struct Row {
	from: From,
	key: Vec<u8>,
	url: String,
	body: String,
	answer: Value,
	at: i64,
}

impl Store {
	pub(crate) async fn neutral(&self) -> eyre::Result<()> {
		let pending: bool = sqlx::query_scalar("SELECT count(*) > 0 FROM sqlite_schema WHERE name = 'queries_cache_neutral'")
			.fetch_one(self.pool())
			.await
			.wrap_err("reading whether the neutral rekey is pending")?;
		if !pending {
			return Ok(());
		}
		let frames = self.frames().await?;
		self.setups(&frames).await?;
		let mut rows = Vec::new();
		let latest: Vec<(Vec<u8>, String, String, i64)> = sqlx::query_as("SELECT key, request, answer, fetched_at FROM queries_cache_legacy WHERE unread IS NULL")
			.fetch_all(self.pool())
			.await
			.wrap_err("reading the legacy answers")?;
		let history: Vec<(Vec<u8>, String, String, i64)> = sqlx::query_as("SELECT key, request, answer, fetched_at FROM queries_history_legacy WHERE unread IS NULL")
			.fetch_all(&self.history)
			.await
			.wrap_err("reading the history's legacy answers")?;
		for (from, (key, request, answer, at)) in latest.into_iter().map(|r| (From::Latest, r)).chain(history.into_iter().map(|r| (From::History, r))) {
			let (url, body) = request.split_once('\n').ok_or_else(|| eyre!("a gop request with no body: {request}"))?;
			rows.push(Row {
				from,
				key,
				url: url.to_owned(),
				body: body.to_owned(),
				answer: serde_json::from_str(&answer).wrap_err_with(|| format!("{request}: a kept answer is not JSON"))?,
				at,
			});
		}
		let mut out: Vec<(AskKey, Value, &Row)> = Vec::new();
		let mut unread: Vec<(&Row, String)> = Vec::new();
		let mut firsts = Vec::new();
		let mut after: HashMap<String, Vec<&Row>> = HashMap::new();
		for r in &rows {
			if r.url == SEARCH {
				let mut b: Value = serde_json::from_str(&r.body).wrap_err_with(|| format!("{}: not JSON", r.body))?;
				match b.as_object_mut().ok_or_else(|| eyre!("{}: not an object", r.body))?.remove("pageToken") {
					None => firsts.push(r),
					Some(t) => after.entry(t.as_str().ok_or_else(|| eyre!("{}: a token is a string", r.body))?.to_owned()).or_default().push(r),
				}
				continue;
			}
			let keyed: eyre::Result<(AskKey, Value)> = match r.url.as_str() {
				"pack" => serde_json::from_str(&r.body).map(|a| (AskKey::Pack(a), r.answer.clone())).wrap_err("a pack's ask"),
				"keywords" => serde_json::from_str(&r.body).map(|a| (AskKey::Keywords(a), r.answer.clone())).wrap_err("keyword data's ask"),
				url if url.starts_with(DETAILS) => gmaps_scan_listing::rekeyed_place(url, &r.answer),
				url => match (gmaps_scan_pack::rekeyed(url, &r.body, &r.answer), gmaps_scan_keywords::rekeyed(url, &r.body, &r.answer)) {
					(Ok(Some((at, answer))), _) => Ok((AskKey::Pack(at), answer)),
					(_, Ok(Some((ask, answer)))) => Ok((AskKey::Keywords(ask), answer)),
					(Err(e), _) | (_, Err(e)) => Err(e),
					(Ok(None), Ok(None)) => Err(eyre!("no request anything here keyed answers by")),
				},
			};
			match keyed {
				Ok((key, answer)) => out.push((key, answer, r)),
				Err(e) => unread.push((r, format!("{e:#}"))),
			}
		}
		let mut nodes: Vec<(Key, Vec<u8>)> = Vec::new();
		for r in firsts {
			let mut pages = vec![&r.answer];
			let mut next = r.answer["nextPageToken"].as_str();
			while let Some(t) = next {
				let Some(p) = after.get(t).and_then(|v| v.iter().min_by_key(|p| p.at)) else { break };
				let mut b: Value = serde_json::from_str(&p.body)?;
				b.as_object_mut().expect("an object, read above").remove("pageToken");
				ensure!(b == serde_json::from_str::<Value>(&r.body)?, "{} is asked after {}, another search", p.body, r.body);
				pages.push(&p.answer);
				next = p.answer["nextPageToken"].as_str();
				after.remove(t);
			}
			let at = point(&r.body)?;
			let mut countries: Vec<Country> = frames.iter().filter(|(_, c, radius)| distance(*c, at) <= *radius).map(|(c, ..)| *c).collect();
			countries.sort_by_key(|c| c.to_string());
			countries.dedup();
			let [country] = countries[..] else {
				unread.push((r, format!("{at:?} is in the frames of {countries:?}, so the language it was answered in is not known")));
				continue;
			};
			match gmaps_scan_listing::rekeyed_listing(&r.body, &pages, country) {
				Ok((key, answer)) => {
					nodes.push((Key::of(&key.to_string()), r.key.clone()));
					out.push((key, answer, r));
				}
				Err(e) => unread.push((r, format!("{e:#}"))),
			}
		}
		for p in after.values().flatten() {
			unread.push((p, "a page after a first page no row holds".to_owned()));
		}
		for (key, answer, r) in &out {
			let request = key.to_string();
			self.keep_query(Scheme::Gop, Key::of(&request), &answer.to_string(), &request, None, from_db(r.at)?)
				.await?
				.map_err(|e| eyre!("keeping {request}: {e}"))?;
		}
		let mut tx = self.begin_write().await?;
		for (new, old) in &nodes {
			sqlx::query("INSERT OR IGNORE INTO queries_cache_nodes (key, lat, lng, node) SELECT $1, lat, lng, node FROM queries_cache_nodes WHERE key = $2")
				.bind(&new.0[..])
				.bind(old)
				.execute(&mut *tx)
				.await
				.wrap_err("noting a rekeyed listing's node")?;
		}
		sqlx::query("DELETE FROM queries_cache_nodes WHERE key NOT IN (SELECT key FROM queries_cache WHERE scheme = 'gop')")
			.execute(&mut *tx)
			.await
			.wrap_err("forgetting the legacy keys' nodes")?;
		for (r, why) in &unread {
			tracing::warn!(url = r.url, body = r.body, why, "a legacy answer nothing explains, moved aside unread");
			if r.from == From::Latest {
				sqlx::query("UPDATE queries_cache_legacy SET unread = $3 WHERE key = $1 AND fetched_at = $2")
					.bind(&r.key)
					.bind(r.at)
					.bind(why)
					.execute(&mut *tx)
					.await
					.wrap_err("marking a legacy answer unread")?;
			}
		}
		for (r, why) in unread.iter().filter(|(r, _)| r.from == From::History) {
			sqlx::query("UPDATE queries_history_legacy SET unread = $3 WHERE key = $1 AND fetched_at = $2")
				.bind(&r.key)
				.bind(r.at)
				.bind(why)
				.execute(&self.history)
				.await
				.wrap_err("marking a legacy version unread")?;
		}
		sqlx::query("DROP TABLE queries_cache_neutral").execute(&mut *tx).await?;
		tx.commit().await.wrap_err("committing the neutral rekey")?;
		tracing::info!(rows = rows.len(), rekeyed = out.len(), unread = unread.len(), "the queries cache rekeyed under its asks");
		Ok(())
	}

	/// Every frame a point was asked from: each area's circle, and each scan's grid of a GBP, with its country.
	async fn frames(&self) -> eyre::Result<Vec<(Country, [f64; 2], f64)>> {
		let mut frames = Vec::new();
		let areas: Vec<(String, f64, f64, i64)> = sqlx::query_as("SELECT country, lat, lng, radius_m FROM areas")
			.fetch_all(self.pool())
			.await
			.wrap_err("reading the areas' frames")?;
		for (country, lat, lng, radius_m) in areas {
			if let Ok(c) = country.parse::<Country>() {
				// placement holds no base there: nothing was studied
				frames.push((c, [lat, lng], radius_m as f64));
			}
		}
		let scans: Vec<(String, String)> = sqlx::query_as(
			"SELECT s.setup, g.country FROM rank_scans s JOIN gmbs g ON g.id = s.gmb_id WHERE g.country IS NOT NULL \
			 UNION SELECT s.setup, g.country FROM rank_scan_schedules s JOIN gmbs g ON g.id = s.gmb_id WHERE g.country IS NOT NULL",
		)
		.fetch_all(self.pool())
		.await
		.wrap_err("reading the scans' grids")?;
		for (setup, country) in scans {
			let Ok(c) = country.parse::<Country>() else { continue }; // as above
			let s: Value = serde_json::from_str(&setup)?;
			let (lat, lng) = (s["center"]["lat"].as_f64(), s["center"]["lng"].as_f64());
			let spacing = s["spacing_m"].as_f64();
			let half = match (&s["shape"]["kind"], s["shape"]["side"].as_f64(), s["shape"]["rings"].as_f64()) {
				(Value::String(k), Some(side), _) if k == "square" => side.div_euclid(2.) * std::f64::consts::SQRT_2,
				(Value::String(k), _, Some(rings)) if k == "rings" => rings,
				_ => bail!("a scan's setup of no shape: {setup}"),
			};
			let (Some(lat), Some(lng), Some(spacing)) = (lat, lng, spacing) else {
				bail!("a scan's setup of no grid: {setup}")
			};
			frames.push((c, [lat, lng], (half + 1.) * spacing));
		}
		Ok(frames)
	}

	/// Each scan's and schedule's setup as the Setup it is now, its id again.
	async fn setups(&self, frames: &[(Country, [f64; 2], f64)]) -> eyre::Result<()> {
		let mut tx = self.begin_write().await?;
		for table in ["rank_scans", "rank_scan_schedules"] {
			let rows: Vec<(i64, String, Option<String>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT s.id, s.setup, g.country FROM {table} s LEFT JOIN gmbs g ON g.id = s.gmb_id")))
				.fetch_all(&mut *tx)
				.await
				.wrap_err_with(|| format!("reading {table}' setups"))?;
			for (id, setup, country) in rows {
				let mut s: Value = serde_json::from_str(&setup)?;
				if s.get("language").is_some() {
					continue; // moved already, by a run a crash cut short
				}
				let at = [
					s["center"]["lat"].as_f64().ok_or_else(|| eyre!("{table} {id}: a setup of no centre"))?,
					s["center"]["lng"].as_f64().ok_or_else(|| eyre!("{table} {id}: a setup of no centre"))?,
				];
				let source = s.get_mut("source").ok_or_else(|| eyre!("{table} {id}: a setup of no source"))?;
				let language = match source["kind"].as_str() {
					Some("places") => {
						*source = serde_json::json!({ "kind": "listing" });
						let country = match country {
							Some(c) => c.parse::<Country>().map_err(|_| eyre!("{table} {id}: a GBP of {c}, where nothing is scanned"))?,
							None => {
								let mut of: Vec<Country> = frames.iter().filter(|(_, c, r)| distance(*c, at) <= *r).map(|(c, ..)| *c).collect();
								of.sort_by_key(|c| c.to_string());
								of.dedup();
								let [c] = of[..] else {
									bail!("{table} {id}: an area's scan at {at:?}, in the frames of {of:?}: its language is not known")
								};
								c
							}
						};
						country.language().to_owned()
					}
					Some("maps_pack") => source
						.as_object_mut()
						.expect("a source is an object")
						.remove("language")
						.and_then(|l| l.as_str().map(str::to_owned))
						.ok_or_else(|| eyre!("{table} {id}: a Maps pack's setup without its language"))?,
					_ => bail!("{table} {id}: a setup of another source: {setup}"),
				};
				s["language"] = language.into();
				let setup: Setup = serde_json::from_value(s).wrap_err_with(|| format!("{table} {id}: a setup moved"))?;
				sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE {table} SET setup = $2, setup_id = $3 WHERE id = $1")))
					.bind(id)
					.bind(serde_json::to_string(&setup)?)
					.bind(setup.id())
					.execute(&mut *tx)
					.await
					.wrap_err_with(|| format!("moving {table} {id}'s setup"))?;
			}
		}
		tx.commit().await.wrap_err("committing the setups moved")
	}
}

/// Where a legacy search was asked about: its rectangle's middle, or its circle's centre.
fn point(body: &str) -> eyre::Result<[f64; 2]> {
	let b: Value = serde_json::from_str(body)?;
	let at = |p: &Value| -> Option<[f64; 2]> { Some([p["latitude"].as_f64()?, p["longitude"].as_f64()?]) };
	if let Some(r) = b.pointer("/locationRestriction/rectangle") {
		let (lo, hi) = (at(&r["low"]).ok_or_else(|| eyre!("{body}"))?, at(&r["high"]).ok_or_else(|| eyre!("{body}"))?);
		return Ok([(lo[0] + hi[0]) / 2., (lo[1] + hi[1]) / 2.]);
	}
	at(&b["locationBias"]["circle"]["center"]).ok_or_else(|| eyre!("{body}: neither a rectangle nor a circle"))
}

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
	let m = 111_320.;
	((a[0] - b[0]) * m).hypot((a[1] - b[1]) * m * a[0].to_radians().cos())
}
