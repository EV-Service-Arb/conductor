//! A person's API keys.

use eyre::WrapErr;
use jiff::Timestamp;
use sa_wire::agent::Approval;
use sqlx::SqliteConnection;
use uuid::Uuid;

use super::{from_db, to_db};
use crate::keys::{Key, Revoked};

pub async fn insert(conn: &mut SqliteConnection, key: &Key, user_id: Uuid, hash: &[u8]) -> eyre::Result<()> {
	sqlx::query("INSERT INTO api_keys (id, user_id, name, hash, tail, approval, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7)")
		.bind(key.id)
		.bind(user_id)
		.bind(&key.name)
		.bind(hash)
		.bind(&key.tail)
		.bind(<&str>::from(key.approval))
		.bind(to_db(key.created_at))
		.execute(&mut *conn)
		.await
		.wrap_err("making an API key")?;
	Ok(())
}

/// The user's live keys, newest first.
pub async fn live(conn: &mut SqliteConnection, user_id: Uuid) -> eyre::Result<Vec<Key>> {
	let rows: Vec<(Uuid, String, String, String, i64, Option<i64>)> =
		sqlx::query_as("SELECT id, name, tail, approval, created_at, used_at FROM api_keys WHERE user_id = $1 AND revoked_at IS NULL ORDER BY created_at DESC")
			.bind(user_id)
			.fetch_all(&mut *conn)
			.await
			.wrap_err("listing a user's API keys")?;
	rows.into_iter()
		.map(|(id, name, tail, a, created, used)| {
			Ok(Key {
				id,
				name,
				tail,
				approval: approval(&a)?,
				created_at: from_db(created)?,
				used_at: used.map(from_db).transpose()?,
			})
		})
		.collect()
}

pub async fn set_approval(conn: &mut SqliteConnection, user_id: Uuid, id: Uuid, approval: Approval) -> eyre::Result<bool> {
	Ok(sqlx::query("UPDATE api_keys SET approval = $3 WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL")
		.bind(id)
		.bind(user_id)
		.bind(<&str>::from(approval))
		.execute(&mut *conn)
		.await
		.wrap_err("setting an API key's approval")?
		.rows_affected()
		== 1)
}

/// A live key by its hash: its id, user, approval and when it was last used.
pub async fn bearer(conn: &mut SqliteConnection, hash: &[u8]) -> eyre::Result<Option<(Uuid, Uuid, Approval, Option<Timestamp>)>> {
	let row: Option<(Uuid, Uuid, String, Option<i64>)> = sqlx::query_as("SELECT id, user_id, approval, used_at FROM api_keys WHERE hash = $1 AND revoked_at IS NULL")
		.bind(hash)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("reading an API key")?;
	row.map(|(id, user_id, a, used)| Ok((id, user_id, approval(&a)?, used.map(from_db).transpose()?))).transpose()
}

pub async fn used(conn: &mut SqliteConnection, id: Uuid, now: Timestamp) -> eyre::Result<()> {
	sqlx::query("UPDATE api_keys SET used_at = $2 WHERE id = $1")
		.bind(id)
		.bind(to_db(now))
		.execute(&mut *conn)
		.await
		.wrap_err("marking an API key used")?;
	Ok(())
}

pub(crate) async fn revoke(conn: &mut SqliteConnection, user_id: Uuid, id: Uuid, why: Revoked, now: Timestamp) -> eyre::Result<bool> {
	Ok(
		sqlx::query("UPDATE api_keys SET revoked_at = $3, revoked_why = $4 WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL")
			.bind(id)
			.bind(user_id)
			.bind(to_db(now))
			.bind(<&str>::from(why))
			.execute(&mut *conn)
			.await
			.wrap_err("revoking an API key")?
			.rows_affected()
			== 1,
	)
}

/// Revokes the user's live keys made before `before`; their ids.
pub(crate) async fn revoke_before(conn: &mut SqliteConnection, user_id: Uuid, before: Timestamp, why: Revoked) -> eyre::Result<Vec<Uuid>> {
	sqlx::query_scalar("UPDATE api_keys SET revoked_at = $2, revoked_why = $3 WHERE user_id = $1 AND created_at < $2 AND revoked_at IS NULL RETURNING id")
		.bind(user_id)
		.bind(to_db(before))
		.bind(<&str>::from(why))
		.fetch_all(&mut *conn)
		.await
		.wrap_err("revoking a user's API keys")
}

fn approval(s: &str) -> eyre::Result<Approval> {
	s.parse().map_err(|e| eyre::eyre!("a key's approval {s:?}: {e}"))
}
