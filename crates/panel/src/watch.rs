//! A GBP's watch: what Google shows of it, read by review_archive's walks of its place and by its gmail's Business
//! Profile grant, compared with the read before. A change goes to its log and to its owner in the write that reads
//! it; the GBP's own row and state stay as they are.
//!
//! ```text
//! walk      review_archive's PROFILES feed: a header a walk, or none shown    free, a walk a day
//! business  accounts.list ▸ locations ▸ :getGoogleUpdated ▸ VoiceOfMerchantState  free; every BUSINESS_EVERY, a
//!           gmail whose grant answered its last check
//! ```

use std::collections::{BTreeMap, BTreeSet};

use eyre::WrapErr;
use jiff::{SignedDuration, Timestamp};
use sa_wire::feeds::{Closed, Header, ProfilePage};
use serde_json::{Value, json};
use sqlx::SqliteConnection;
use uuid::Uuid;

use crate::{
	Panel, Refused,
	gmbs::{Changed, Event, Field, Gmb},
	seal::{gmail_business_grant_aad, gmail_business_secret_aad},
	store::{connections as connections_db, gmbs as gmbs_db, watch as db},
};
pub use crate::{
	business::BusinessProfile,
	store::watch::{Standing, Via},
};
use crate::store::watch::Seen;

/// How often a gmail's Business Profile is read.
const BUSINESS_EVERY: SignedDuration = SignedDuration::from_hours(12);

/// A walk that shows no place this many times running is off Maps: one alone is also a page that did not load.
const MISSES: i64 = 2;

/// Google's Business Profile APIs, as a gmail's grant reads them.
pub trait Profiles: Sync {
	/// The gmail's locations as Google shows them, or what Google refused.
	fn locations(&self, grant: Credentials<'_>) -> impl Future<Output = eyre::Result<Result<Vec<Location>, String>>> + Send;
}

/// A gmail's Business Profile client and its grant, unsealed.
#[derive(Clone, Copy)]
pub struct Credentials<'a> {
	pub client_id: &'a str,
	pub secret: &'a str,
	pub refresh: &'a str,
}

/// A field Google shows otherwise than the merchant set it.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
	pub ours: Value,
	pub google: Value,
}

/// A location of a gmail's Business Profile.
#[derive(Clone, Debug, PartialEq)]
pub struct Location {
	pub place_id: String,
	/// Those of its fields Google holds against ours.
	pub google: BTreeMap<Field, Held>,
	pub standing: Standing,
}

/// What a source last read of a GBP on Google.
#[derive(Clone, Debug, PartialEq, schemars::JsonSchema, serde::Serialize)]
#[schemars(rename = "WatchRead")]
pub struct Read {
	pub standing: Standing,
	pub read_at: Timestamp,
}

/// A GBP's watch, by each source.
#[derive(Clone, Debug, PartialEq, schemars::JsonSchema, serde::Serialize)]
pub struct Watch {
	/// review_archive's last walk of its place; none until one read it.
	pub walk: Option<Read>,
	/// Its gmail's last Business Profile read of it; none until one answered.
	pub business: Option<Read>,
	/// What Google refused its gmail's last Business Profile read.
	pub business_error: Option<String>,
}

fn seen_of(h: &Header) -> Seen {
	BTreeMap::from([
		(Field::Name, json!(h.name)),
		(Field::Category, json!(h.category)),
		(Field::Address, json!(h.address)),
		(Field::Phone, json!(h.phone)),
		(Field::Website, json!(h.website)),
		(Field::Hours, json!(h.hours)),
	])
}

impl Panel {
	/// Where review_archive's profile feed is taken to.
	pub async fn profiles_after(&self) -> eyre::Result<i64> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for the profile feed's cursor")?;
		db::cursor(&mut conn).await
	}

	/// A page of review_archive's profile feed, asked for after `after`, each walk compared with the one before
	/// it, and the cursor moved to its `next`, in one write. How many were taken.
	pub async fn take_profiles(&self, page: ProfilePage, after: i64, now: Timestamp) -> eyre::Result<usize> {
		let last = page.profiles.last().map_or(after, |p| p.seq);
		eyre::ensure!(page.next == last, "review_archive answered next {} for a page ending at {last}", page.next);
		let mut prev = after;
		for p in &page.profiles {
			eyre::ensure!(p.seq > prev, "profile {} after {prev}: seqs ascend past the cursor", p.seq);
			prev = p.seq;
		}
		if page.profiles.is_empty() {
			return Ok(0);
		}
		let mut tx = self.store.begin_write().await?;
		eyre::ensure!(db::move_cursor(&mut tx, after..last).await?, "a page of profiles after {after}, the cursor elsewhere");
		for p in &page.profiles {
			let Some(gmb) = gmbs_db::gmb_of(&mut tx, None, p.gmb_id).await? else {
				continue; // removed: its walks end with the snapshot that drops it
			};
			if !gmb.enabled {
				continue; // off: review_archive walks none of its tracks once it hears so (docs/ARCHITECTURE.md, Tokens and GBPs)
			}
			let was = db::watched(&mut tx, gmb.id, Via::Walk).await?;
			let now_read = match (&p.header, was) {
				(Some(h), was) => {
					let seen = seen_of(h);
					let changes = match &was {
						Some(w) if w.lang == p.lang && !w.seen.is_empty() => diff(&w.seen, &seen),
						_ => vec![], // a baseline: the first read, or a page in another language
					};
					self.told_changes(&mut tx, &gmb, Via::Walk, changes, p.seen_at, now).await?;
					let standing = match h.closed {
						None => Standing::Live,
						Some(Closed::Temporarily) => Standing::ClosedTemporarily,
						Some(Closed::Permanently) => Standing::ClosedPermanently,
					};
					self.told_standing(&mut tx, &gmb, Via::Walk, (was.and_then(|w| w.standing), standing), p.seen_at, now).await?;
					db::Watched {
						seen,
						lang: p.lang.clone(),
						standing: Some(standing),
						misses: 0,
						read_at: p.seen_at,
					}
				}
				(None, was) => {
					let mut w = was.unwrap_or_else(|| db::Watched {
						seen: Seen::new(),
						lang: p.lang.clone(),
						standing: None,
						misses: 0,
						read_at: p.seen_at,
					});
					w.misses += 1;
					w.read_at = p.seen_at;
					if w.misses >= MISSES {
						self.told_standing(&mut tx, &gmb, Via::Walk, (w.standing, Standing::OffMaps), p.seen_at, now).await?;
						w.standing = Some(Standing::OffMaps);
					}
					w
				}
			};
			db::put(&mut tx, gmb.id, Via::Walk, &now_read).await?;
		}
		tx.commit().await.wrap_err("committing a page of profiles")?;
		Ok(page.profiles.len())
	}

	/// The gmails due a Business Profile read: their grant answered its last check, and they were not read for
	/// [`BUSINESS_EVERY`].
	pub async fn watch_business_due(&self, now: Timestamp) -> eyre::Result<Vec<i64>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for the Business Profile reads due")?;
		db::business_due(&mut conn, now - BUSINESS_EVERY).await
	}

	/// The gmail's GBPs read on its Business Profile through `google`, each compared with the read before; what
	/// Google refused, recorded and told by none: a grant that fails is `connection_lost`'s.
	pub async fn watch_business(&self, gmail: i64, google: &impl Profiles, now: Timestamp) -> eyre::Result<()> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a Business Profile read")?;
		let Some((b, secret, Some(grant))) = connections_db::business(&mut conn, gmail).await? else {
			return Ok(()); // its client or grant removed since it was due
		};
		drop(conn);
		let secret = self.unseal(&gmail_business_secret_aad(gmail), &secret)?;
		let refresh = self.unseal(&gmail_business_grant_aad(gmail), &grant)?;
		let credentials = Credentials {
			client_id: &b.client_id,
			secret: &secret,
			refresh: &refresh,
		};
		let answer = google.locations(credentials).await.wrap_err_with(|| format!("reading gmail {gmail}'s Business Profile"))?;
		let mut tx = self.store.begin_write().await?;
		let locations = match answer {
			Ok(l) => l,
			Err(said) => {
				db::business_read(&mut tx, gmail, now, Some(&said)).await?;
				return tx.commit().await.wrap_err("committing a Business Profile refusal");
			}
		};
		db::business_read(&mut tx, gmail, now, None).await?;
		for (id, place) in db::placed(&mut tx, gmail).await? {
			let gmb = gmbs_db::gmb_of(&mut tx, None, id).await?.expect("listed in this write");
			let was = db::watched(&mut tx, id, Via::Business).await?;
			let standing = was.as_ref().and_then(|w| w.standing);
			let read = match locations.iter().find(|l| l.place_id == place) {
				Some(l) => {
					let seen: Seen = l.google.iter().map(|(f, h)| (*f, h.google.clone())).collect();
					let changes = l
						.google
						.iter()
						.filter(|(f, h)| was.as_ref().and_then(|w| w.seen.get(f)) != Some(&h.google))
						.map(|(f, h)| Changed {
							field: *f,
							from: h.ours.clone(),
							to: h.google.clone(),
						})
						.collect();
					self.told_changes(&mut tx, &gmb, Via::Business, changes, now, now).await?;
					self.told_standing(&mut tx, &gmb, Via::Business, (standing, l.standing), now, now).await?;
					db::Watched {
						seen,
						lang: String::new(),
						standing: Some(l.standing),
						misses: 0,
						read_at: now,
					}
				}
				None => {
					self.told_standing(&mut tx, &gmb, Via::Business, (standing, Standing::Unlisted), now, now).await?;
					db::Watched {
						seen: was.map(|w| w.seen).unwrap_or_default(),
						lang: String::new(),
						standing: Some(Standing::Unlisted),
						misses: 0,
						read_at: now,
					}
				}
			};
			db::put(&mut tx, id, Via::Business, &read).await?;
		}
		tx.commit().await.wrap_err("committing a Business Profile read")
	}

	/// `owner`'s GBP `gmb`'s watch.
	pub async fn watch_of(&self, owner: Uuid, gmb: i64) -> eyre::Result<Result<Watch, Refused>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a GBP's watch")?;
		let Some(g) = gmbs_db::gmb_of(&mut conn, Some(owner), gmb).await? else {
			return Ok(Err(Refused::NotFound));
		};
		let read = |w: db::Watched| {
			Some(Read {
				standing: w.standing?, // no walk has shown its place yet: not read
				read_at: w.read_at,
			})
		};
		let business_error = match g.gmail_id {
			Some(gmail) => db::business_error(&mut conn, gmail).await?,
			None => None,
		};
		Ok(Ok(Watch {
			walk: db::watched(&mut conn, gmb, Via::Walk).await?.and_then(read),
			business: db::watched(&mut conn, gmb, Via::Business).await?.and_then(read),
			business_error,
		}))
	}

	/// `changes` read by `via` at `at`, in the GBP's log and told; none, nothing.
	async fn told_changes(&self, tx: &mut SqliteConnection, gmb: &Gmb, via: Via, changes: Vec<Changed>, at: Timestamp, now: Timestamp) -> eyre::Result<()> {
		if changes.is_empty() {
			return Ok(());
		}
		self.tell_gbp_changed(tx, gmb, via, &changes, at, now).await?;
		gmbs_db::log(tx, Some(gmb.id), gmb.gmail_id, None, now, &Event::GoogleChanged { via, changes }).await
	}

	/// `from` → `to` read by `via` at `at`, in the GBP's log and told; the same, or a first read live, nothing.
	async fn told_standing(&self, tx: &mut SqliteConnection, gmb: &Gmb, via: Via, (from, to): (Option<Standing>, Standing), at: Timestamp, now: Timestamp) -> eyre::Result<()> {
		if from == Some(to) || (from.is_none() && to == Standing::Live) {
			return Ok(()); // a first read of a live GBP is what it was taken for
		}
		gmbs_db::log(tx, Some(gmb.id), gmb.gmail_id, None, now, &Event::Standing { via, from, to }).await?;
		self.tell_gbp_standing(tx, gmb, via, (from, to), at, now).await
	}
}

/// Each field `before` → `after` changed.
fn diff(before: &Seen, after: &Seen) -> Vec<Changed> {
	let fields: BTreeSet<Field> = before.keys().chain(after.keys()).copied().collect();
	fields
		.into_iter()
		.filter_map(|field| {
			let (from, to) = (before.get(&field).cloned().unwrap_or(Value::Null), after.get(&field).cloned().unwrap_or(Value::Null));
			(from != to).then_some(Changed { field, from, to })
		})
		.collect()
}
