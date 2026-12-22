//! Calls a bearer's level held, until their person decides them.

use eyre::WrapErr;
use jiff::Timestamp;
use sqlx::SqliteConnection;
use uuid::Uuid;

use super::{from_db, to_db};
use crate::held::Hold;

/// A held call as it stands.
pub struct Held {
	pub user_id: Uuid,
	pub bearer: Uuid,
	pub binding: Vec<u8>,
	pub expires_at: Timestamp,
	/// `None`: not decided.
	pub run: Option<bool>,
	pub used: bool,
}

/// The call of `h`'s bearer and request still waiting for its person at `now`, and until when.
pub async fn pending(conn: &mut SqliteConnection, h: &Hold<'_>, now: Timestamp) -> eyre::Result<Option<(Uuid, Timestamp)>> {
	let row: Option<(Uuid, i64)> = sqlx::query_as("SELECT id, expires_at FROM held_calls WHERE user_id = $1 AND bearer = $2 AND binding = $3 AND run IS NULL AND expires_at > $4")
		.bind(h.user)
		.bind(h.bearer)
		.bind(&h.binding[..])
		.bind(to_db(now))
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("reading a pending held call")?;
	row.map(|(id, until)| Ok((id, from_db(until)?))).transpose()
}

pub async fn insert(conn: &mut SqliteConnection, id: Uuid, h: &Hold<'_>, now: Timestamp, until: Timestamp) -> eyre::Result<()> {
	sqlx::query("INSERT INTO held_calls (id, user_id, bearer, binding, created_at, expires_at) VALUES ($1, $2, $3, $4, $5, $6)")
		.bind(id)
		.bind(h.user)
		.bind(h.bearer)
		.bind(&h.binding[..])
		.bind(to_db(now))
		.bind(to_db(until))
		.execute(&mut *conn)
		.await
		.wrap_err("holding a call")?;
	Ok(())
}

/// Whether call `id` runs now as `h`'s request: its person ran it, it has not run, and it has not expired. True once.
pub async fn admit(conn: &mut SqliteConnection, id: Uuid, h: &Hold<'_>, now: Timestamp) -> eyre::Result<bool> {
	Ok(
		sqlx::query("UPDATE held_calls SET used_at = $5 WHERE id = $1 AND user_id = $2 AND bearer = $3 AND binding = $4 AND run = 1 AND used_at IS NULL AND expires_at > $5")
			.bind(id)
			.bind(h.user)
			.bind(h.bearer)
			.bind(&h.binding[..])
			.bind(to_db(now))
			.execute(&mut *conn)
			.await
			.wrap_err("admitting a held call")?
			.rows_affected()
			== 1,
	)
}

pub async fn of(conn: &mut SqliteConnection, id: Uuid) -> eyre::Result<Option<Held>> {
	type Row = (Uuid, Uuid, Vec<u8>, i64, Option<i64>, Option<i64>);
	let row: Option<Row> = sqlx::query_as("SELECT user_id, bearer, binding, expires_at, run, used_at FROM held_calls WHERE id = $1")
		.bind(id)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("reading a held call")?;
	row.map(|(user_id, bearer, binding, until, run, used)| {
		Ok(Held {
			user_id,
			bearer,
			binding,
			expires_at: from_db(until)?,
			run: run.map(|r| r == 1),
			used: used.is_some(),
		})
	})
	.transpose()
}

/// Whether `owner`'s call `id`, undecided and unexpired, is decided now.
pub async fn decide(conn: &mut SqliteConnection, id: Uuid, owner: Uuid, run: bool, now: Timestamp) -> eyre::Result<bool> {
	Ok(
		sqlx::query("UPDATE held_calls SET run = $3, decided_at = $4 WHERE id = $1 AND user_id = $2 AND run IS NULL AND expires_at > $4")
			.bind(id)
			.bind(owner)
			.bind(i64::from(run))
			.bind(to_db(now))
			.execute(&mut *conn)
			.await
			.wrap_err("deciding a held call")?
			.rows_affected()
			== 1,
	)
}

/// What a person tells a bearer by: an API key's name and its last four characters, or a grant's client and its id's.
pub async fn named(conn: &mut SqliteConnection, bearer: Uuid) -> eyre::Result<(String, String)> {
	let key: Option<(String, String)> = sqlx::query_as("SELECT name, tail FROM api_keys WHERE id = $1")
		.bind(bearer)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("naming an API key")?;
	if let Some(key) = key {
		return Ok(key);
	}
	let client: Option<String> = sqlx::query_scalar("SELECT c.name FROM mcp_grants g JOIN oauth_clients c ON c.client_id = g.client_id WHERE g.id = $1")
		.bind(bearer)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("naming an MCP grant")?
		.ok_or_else(|| eyre::eyre!("bearer {bearer} is no API key nor MCP grant"))?;
	let id = bearer.simple().to_string();
	Ok((client.unwrap_or_else(|| "An MCP client".to_owned()), id[id.len() - 4..].to_owned())) // a client may register no name
}
