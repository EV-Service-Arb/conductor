//! The sa scope's people as concierge's streams tell them, read without their session.

use eyre::WrapErr;
use sa_auth::PermissionSet;
use sqlx::SqliteConnection;
use uuid::Uuid;

use crate::scope::{Standing, Stream};

/// What a grant knows of its user before the streams do: their consenting session's GetMe.
pub async fn seed(conn: &mut SqliteConnection, user_id: Uuid, permissions: &PermissionSet, email_verified: bool) -> eyre::Result<()> {
	let permissions = serde_json::to_string(&permissions.iter().collect::<Vec<_>>()).wrap_err("serializing permissions")?;
	sqlx::query(
		"INSERT INTO scope_users (user_id, permissions, email_verified, grants_sequence, suspended, lifecycle_sequence) VALUES ($1, $2, $3, 0, 0, 0) \
		 ON CONFLICT (user_id) DO UPDATE SET permissions = COALESCE(permissions, excluded.permissions), email_verified = COALESCE(email_verified, excluded.email_verified)",
	)
	.bind(user_id)
	.bind(&permissions)
	.bind(email_verified)
	.execute(&mut *conn)
	.await
	.wrap_err("seeding a user's standing")?;
	Ok(())
}

/// The user's key on banking, as concierge tells it: set once, never another.
pub async fn subject(conn: &mut SqliteConnection, user_id: Uuid, auth_subject: &str) -> eyre::Result<()> {
	sqlx::query(
		"INSERT INTO scope_users (user_id, grants_sequence, suspended, lifecycle_sequence, auth_subject) VALUES ($1, 0, 0, 0, $2) \
		 ON CONFLICT (user_id) DO UPDATE SET auth_subject = excluded.auth_subject WHERE scope_users.auth_subject IS NULL",
	)
	.bind(user_id)
	.bind(auth_subject)
	.execute(&mut *conn)
	.await
	.wrap_err("setting a user's key on banking")?;
	let held: Option<String> = sqlx::query_scalar("SELECT auth_subject FROM scope_users WHERE user_id = $1")
		.bind(user_id)
		.fetch_one(&mut *conn)
		.await
		.wrap_err("reading a user's key on banking")?;
	eyre::ensure!(held.as_deref() == Some(auth_subject), "concierge told {user_id} is {auth_subject} on banking, held {held:?}");
	Ok(())
}

/// Sets the user's permissions as of `sequence`, when it is past the one held.
pub async fn grants(conn: &mut SqliteConnection, user_id: Uuid, sequence: i64, permissions: &[String]) -> eyre::Result<()> {
	let permissions = serde_json::to_string(permissions).wrap_err("serializing permissions")?;
	sqlx::query(
		"INSERT INTO scope_users (user_id, permissions, grants_sequence, suspended, lifecycle_sequence) VALUES ($1, $2, $3, 0, 0) \
		 ON CONFLICT (user_id) DO UPDATE SET permissions = excluded.permissions, grants_sequence = excluded.grants_sequence \
		 WHERE excluded.grants_sequence > scope_users.grants_sequence",
	)
	.bind(user_id)
	.bind(&permissions)
	.bind(sequence)
	.execute(&mut *conn)
	.await
	.wrap_err("applying a user's grants")?;
	Ok(())
}

/// Sets the user's lifecycle as of `sequence`, when it is past the one held: `suspended` and,
/// where the event says it, whether their address is verified. `true`: it was applied.
pub async fn lifecycle(conn: &mut SqliteConnection, user_id: Uuid, sequence: i64, suspended: bool, email_verified: Option<bool>) -> eyre::Result<bool> {
	Ok(sqlx::query(
		"INSERT INTO scope_users (user_id, email_verified, grants_sequence, suspended, lifecycle_sequence) VALUES ($1, $2, 0, $3, $4) \
		 ON CONFLICT (user_id) DO UPDATE SET suspended = excluded.suspended, lifecycle_sequence = excluded.lifecycle_sequence, \
		 email_verified = COALESCE(excluded.email_verified, scope_users.email_verified) \
		 WHERE excluded.lifecycle_sequence > scope_users.lifecycle_sequence",
	)
	.bind(user_id)
	.bind(email_verified)
	.bind(suspended)
	.bind(sequence)
	.execute(&mut *conn)
	.await
	.wrap_err("applying a user's lifecycle")?
	.rows_affected()
		== 1)
}

/// Whether the user is suspended as their row stands; `false` for one not told yet.
pub async fn suspended(conn: &mut SqliteConnection, user_id: Uuid) -> eyre::Result<bool> {
	Ok(sqlx::query_scalar::<_, bool>("SELECT suspended FROM scope_users WHERE user_id = $1")
		.bind(user_id)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("reading whether a user is suspended")?
		.is_some_and(|s| s))
}

pub async fn standing(conn: &mut SqliteConnection, user_id: Uuid) -> eyre::Result<Option<Standing>> {
	let row: Option<(Option<String>, Option<bool>, bool)> = sqlx::query_as("SELECT permissions, email_verified, suspended FROM scope_users WHERE user_id = $1")
		.bind(user_id)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("reading a user's standing")?;
	let Some((permissions, email_verified, suspended)) = row else { return Ok(None) };
	let (Some(permissions), Some(email_verified)) = (permissions, email_verified) else {
		eyre::bail!("a user with a grant has a standing seeded");
	};
	let permissions: Vec<String> = serde_json::from_str(&permissions).wrap_err("a user's stored permissions")?;
	Ok(Some(Standing {
		permissions: permissions.into_iter().collect(),
		email_verified,
		suspended,
	}))
}

pub async fn cursor(conn: &mut SqliteConnection, stream: Stream) -> eyre::Result<i64> {
	Ok(sqlx::query_scalar("SELECT position FROM concierge_cursors WHERE stream = $1")
		.bind(<&str>::from(stream))
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("reading a concierge cursor")?
		.unwrap_or(0)) // no row: the stream not read yet, from its beginning
}

pub async fn set_cursor(conn: &mut SqliteConnection, stream: Stream, position: i64) -> eyre::Result<()> {
	sqlx::query("INSERT INTO concierge_cursors (stream, position) VALUES ($1, $2) ON CONFLICT (stream) DO UPDATE SET position = excluded.position")
		.bind(<&str>::from(stream))
		.bind(position)
		.execute(&mut *conn)
		.await
		.wrap_err("moving a concierge cursor")?;
	Ok(())
}
