//! A GBP's watch: what each source last read of it on Google (`gmb_watch`), a gmail's last Business Profile pass
//! (`gmail_watch`), and how far review_archive's profile feed is taken.

use std::collections::BTreeMap;

use eyre::WrapErr;
use jiff::Timestamp;
use sqlx::SqliteConnection;

use super::{from_db, gmbs::Field, to_db};

/// Each field as Google shows it.
pub type Seen = BTreeMap<Field, serde_json::Value>;

/// What reads a GBP on Google.
#[derive(Clone, Copy, Debug, Eq, PartialEq, strum::AsRefStr, serde::Deserialize, strum::EnumString, schemars::JsonSchema, serde::Serialize)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "WatchVia")]
#[strum(serialize_all = "snake_case")]
pub enum Via {
	/// review_archive's walk of its place on Maps.
	Walk,
	/// Its gmail's Business Profile grant.
	Business,
}

/// Where a GBP stands with Google.
#[derive(Clone, Copy, Debug, Eq, PartialEq, strum::AsRefStr, serde::Deserialize, strum::Display, strum::EnumString, schemars::JsonSchema, serde::Serialize)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "GoogleStanding")]
#[strum(serialize_all = "snake_case")]
pub enum Standing {
	Live,
	/// Google holds its verification.
	Pending,
	Unverified,
	/// Another account claims it.
	Conflict,
	Suspended,
	Disabled,
	/// Not among its gmail's locations.
	Unlisted,
	/// Maps shows no place for its id.
	OffMaps,
	ClosedTemporarily,
	ClosedPermanently,
}
impl Standing {
	/// As a move to it is told.
	pub fn tier(self) -> sa_alerts::Tier {
		match self {
			Self::Live => sa_alerts::Tier::Info,
			Self::Pending | Self::Unverified => sa_alerts::Tier::Important,
			Self::Conflict | Self::Suspended | Self::Disabled | Self::Unlisted | Self::OffMaps | Self::ClosedTemporarily | Self::ClosedPermanently => sa_alerts::Tier::Urgent,
		}
	}
}

/// What a source last read of a GBP.
#[derive(Clone, Debug, PartialEq)]
pub struct Watched {
	pub seen: Seen,
	/// The walk's page language `seen` is in; empty for business.
	pub lang: String,
	/// None: no walk has shown its place yet.
	pub standing: Option<Standing>,
	/// Walks running that showed no place.
	pub misses: i64,
	pub read_at: Timestamp,
}

pub async fn watched(conn: &mut SqliteConnection, gmb: i64, via: Via) -> eyre::Result<Option<Watched>> {
	let row: Option<(String, String, Option<String>, i64, i64)> = sqlx::query_as("SELECT seen, lang, standing, misses, read_at FROM gmb_watch WHERE gmb_id = $1 AND via = $2")
		.bind(gmb)
		.bind(via.as_ref())
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("reading a GBP's watch")?;
	row.map(|(seen, lang, standing, misses, read_at)| {
		Ok(Watched {
			seen: serde_json::from_str(&seen).wrap_err("a watch's seen")?,
			standing: standing.map(|s| s.parse().wrap_err_with(|| format!("a watch's standing {s}"))).transpose()?,
			read_at: from_db(read_at)?,
			lang,
			misses,
		})
	})
	.transpose()
}

pub async fn put(conn: &mut SqliteConnection, gmb: i64, via: Via, w: &Watched) -> eyre::Result<()> {
	sqlx::query(
		"INSERT INTO gmb_watch (gmb_id, via, seen, lang, standing, misses, read_at) VALUES ($1, $2, $3, $4, $5, $6, $7) \
		 ON CONFLICT (gmb_id, via) DO UPDATE SET seen = excluded.seen, lang = excluded.lang, standing = excluded.standing, misses = excluded.misses, read_at = excluded.read_at",
	)
	.bind(gmb)
	.bind(via.as_ref())
	.bind(serde_json::to_string(&w.seen).expect("a seen serializes"))
	.bind(&w.lang)
	.bind(w.standing.as_ref().map(AsRef::<str>::as_ref))
	.bind(w.misses)
	.bind(to_db(w.read_at))
	.execute(&mut *conn)
	.await
	.wrap_err("writing a GBP's watch")?;
	Ok(())
}

pub async fn cursor(conn: &mut SqliteConnection) -> eyre::Result<i64> {
	sqlx::query_scalar("SELECT after FROM gmb_watch_cursor WHERE id = 1")
		.fetch_one(&mut *conn)
		.await
		.wrap_err("reading the profile feed's cursor")
}

/// `moved.start` → `moved.end`; `false` when the cursor is not at the start.
pub async fn move_cursor(conn: &mut SqliteConnection, moved: std::ops::Range<i64>) -> eyre::Result<bool> {
	let done = sqlx::query("UPDATE gmb_watch_cursor SET after = $2 WHERE id = 1 AND after = $1")
		.bind(moved.start)
		.bind(moved.end)
		.execute(&mut *conn)
		.await
		.wrap_err("moving the profile feed's cursor")?;
	Ok(done.rows_affected() == 1)
}

/// The gmail's GBPs not removed, switched on and with a place: each with its place id.
pub async fn placed(conn: &mut SqliteConnection, gmail: i64) -> eyre::Result<Vec<(i64, String)>> {
	sqlx::query_as(
		"SELECT b.id, b.place_id FROM gmbs b WHERE b.gmail_id = $1 AND b.removed_at IS NULL AND b.place_id IS NOT NULL \
		 AND NOT EXISTS (SELECT 1 FROM gmbs_off o WHERE o.gmb_id = b.id) ORDER BY b.id",
	)
	.bind(gmail)
	.fetch_all(&mut *conn)
	.await
	.wrap_err("listing a gmail's GBPs on Google")
}

/// The gmails whose Business Profile grant answered its last check, not read since `since`.
pub async fn business_due(conn: &mut SqliteConnection, since: Timestamp) -> eyre::Result<Vec<i64>> {
	sqlx::query_scalar(
		"SELECT b.gmail_id FROM gmail_business b JOIN gmails g ON g.id = b.gmail_id LEFT JOIN gmail_watch w ON w.gmail_id = b.gmail_id \
		 WHERE g.removed_at IS NULL AND b.grant_sealed IS NOT NULL AND b.checked_at IS NOT NULL AND b.check_error IS NULL AND (w.read_at IS NULL OR w.read_at <= $1) ORDER BY b.gmail_id",
	)
	.bind(to_db(since))
	.fetch_all(&mut *conn)
	.await
	.wrap_err("listing the gmails due a Business Profile read")
}

/// The gmail's Business Profile pass, and what Google refused it.
pub async fn business_read(conn: &mut SqliteConnection, gmail: i64, at: Timestamp, error: Option<&str>) -> eyre::Result<()> {
	sqlx::query("INSERT INTO gmail_watch (gmail_id, read_at, error) VALUES ($1, $2, $3) ON CONFLICT (gmail_id) DO UPDATE SET read_at = excluded.read_at, error = excluded.error")
		.bind(gmail)
		.bind(to_db(at))
		.bind(error)
		.execute(&mut *conn)
		.await
		.wrap_err("recording a gmail's Business Profile read")?;
	Ok(())
}

/// What Google refused the gmail's last Business Profile pass; none, none read or none refused.
pub async fn business_error(conn: &mut SqliteConnection, gmail: i64) -> eyre::Result<Option<String>> {
	let row: Option<(Option<String>,)> = sqlx::query_as("SELECT error FROM gmail_watch WHERE gmail_id = $1")
		.bind(gmail)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("reading a gmail's Business Profile read")?;
	Ok(row.and_then(|(error,)| error))
}
