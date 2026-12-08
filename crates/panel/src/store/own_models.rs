//! A person's own credentials with the providers of models: each under its own key (a DEK) that custody wraps,
//! then sealed. A row with no `dek_wrapped` is under the data key alone, until it is wrapped.

use eyre::WrapErr;
use jiff::Timestamp;
use sa_core::prices::Provider;
use sqlx::SqliteConnection;
use uuid::Uuid;

use super::{
	connections::{Checked, Sealed},
	from_db, to_db,
};

/// A person's Claude, as they see it: never its token.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Claude {
	pub set_at: Timestamp,
	pub expires_at: Timestamp,
	pub checked: Checked,
}

/// A person's OpenAI key, as they see it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpenAi {
	pub last4: String,
	pub set_at: Timestamp,
	pub checked: Checked,
}

/// A credential as stored.
pub(crate) struct Held {
	pub(crate) sealed: Sealed,
	/// Its DEK, as custody wrapped it; `None`: it is under the data key alone.
	pub(crate) wrapped: Option<Vec<u8>>,
}

fn table(of: Provider) -> (&'static str, &'static str) {
	match of {
		Provider::Claude => ("user_claude", "token_sealed"),
		Provider::OpenAi => ("user_openai", "key_sealed"),
	}
}

pub(crate) async fn claude(conn: &mut SqliteConnection, user: Uuid) -> eyre::Result<Option<(Claude, Held)>> {
	type Row = (Vec<u8>, Vec<u8>, Option<Vec<u8>>, i64, i64, i64, Option<String>);
	let row: Option<Row> = sqlx::query_as("SELECT token_sealed, data_key_fp, dek_wrapped, set_at, expires_at, checked_at, check_error FROM user_claude WHERE user_id = $1")
		.bind(user)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("loading a person's Claude")?;
	row.map(|(blob, data_key_fp, wrapped, set_at, expires_at, at, error)| {
		let claude = Claude {
			set_at: from_db(set_at)?,
			expires_at: from_db(expires_at)?,
			checked: Checked { at: from_db(at)?, error },
		};
		Ok((
			claude,
			Held {
				sealed: Sealed { blob, data_key_fp },
				wrapped,
			},
		))
	})
	.transpose()
}

/// Checked when set: a refused one is never stored.
pub(crate) async fn set_claude(conn: &mut SqliteConnection, user: Uuid, token: &Sealed, wrapped: &[u8], expires_at: Timestamp, now: Timestamp) -> eyre::Result<()> {
	sqlx::query(
		"INSERT INTO user_claude (user_id, token_sealed, data_key_fp, dek_wrapped, set_at, expires_at, checked_at, check_error) VALUES ($1, $2, $3, $4, $5, $6, $5, NULL) \
		 ON CONFLICT (user_id) DO UPDATE SET token_sealed = excluded.token_sealed, data_key_fp = excluded.data_key_fp, dek_wrapped = excluded.dek_wrapped, \
		 set_at = excluded.set_at, expires_at = excluded.expires_at, checked_at = excluded.checked_at, check_error = NULL",
	)
	.bind(user)
	.bind(&token.blob)
	.bind(&token.data_key_fp)
	.bind(wrapped)
	.bind(to_db(now))
	.bind(to_db(expires_at))
	.execute(&mut *conn)
	.await
	.wrap_err("setting a person's Claude")?;
	Ok(())
}

pub(crate) async fn openai(conn: &mut SqliteConnection, user: Uuid) -> eyre::Result<Option<(OpenAi, Held)>> {
	type Row = (Vec<u8>, Vec<u8>, Option<Vec<u8>>, String, i64, i64, Option<String>);
	let row: Option<Row> = sqlx::query_as("SELECT key_sealed, data_key_fp, dek_wrapped, last4, set_at, checked_at, check_error FROM user_openai WHERE user_id = $1")
		.bind(user)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("loading a person's OpenAI key")?;
	row.map(|(blob, data_key_fp, wrapped, last4, set_at, at, error)| {
		let openai = OpenAi {
			last4,
			set_at: from_db(set_at)?,
			checked: Checked { at: from_db(at)?, error },
		};
		Ok((
			openai,
			Held {
				sealed: Sealed { blob, data_key_fp },
				wrapped,
			},
		))
	})
	.transpose()
}

/// Checked when set: a refused one is never stored.
pub(crate) async fn set_openai(conn: &mut SqliteConnection, user: Uuid, last4: &str, key: &Sealed, wrapped: &[u8], now: Timestamp) -> eyre::Result<()> {
	sqlx::query(
		"INSERT INTO user_openai (user_id, key_sealed, data_key_fp, dek_wrapped, last4, set_at, checked_at, check_error) VALUES ($1, $2, $3, $4, $5, $6, $6, NULL) \
		 ON CONFLICT (user_id) DO UPDATE SET key_sealed = excluded.key_sealed, data_key_fp = excluded.data_key_fp, dek_wrapped = excluded.dek_wrapped, \
		 last4 = excluded.last4, set_at = excluded.set_at, checked_at = excluded.checked_at, check_error = NULL",
	)
	.bind(user)
	.bind(&key.blob)
	.bind(&key.data_key_fp)
	.bind(wrapped)
	.bind(last4)
	.bind(to_db(now))
	.execute(&mut *conn)
	.await
	.wrap_err("setting a person's OpenAI key")?;
	Ok(())
}

/// Those under the data key alone.
pub(crate) async fn unwrapped(conn: &mut SqliteConnection) -> eyre::Result<Vec<(Uuid, Provider)>> {
	let claude: Vec<Uuid> = sqlx::query_scalar("SELECT user_id FROM user_claude WHERE dek_wrapped IS NULL")
		.fetch_all(&mut *conn)
		.await
		.wrap_err("a person's Claude under the data key alone")?;
	let openai: Vec<Uuid> = sqlx::query_scalar("SELECT user_id FROM user_openai WHERE dek_wrapped IS NULL")
		.fetch_all(&mut *conn)
		.await
		.wrap_err("a person's OpenAI key under the data key alone")?;
	Ok(claude
		.into_iter()
		.map(|u| (u, Provider::Claude))
		.chain(openai.into_iter().map(|u| (u, Provider::OpenAi)))
		.collect())
}

/// `of` sealed anew under its DEK, if it is still the one `was` under the data key alone; `false`: it changed since.
pub(crate) async fn wrapped(conn: &mut SqliteConnection, user: Uuid, of: Provider, was: &[u8], now: &Sealed, wrapped: &[u8]) -> eyre::Result<bool> {
	let (table, column) = table(of);
	let done = sqlx::query(sqlx::AssertSqlSafe(format!(
		"UPDATE {table} SET {column} = $3, data_key_fp = $4, dek_wrapped = $5 WHERE user_id = $1 AND {column} = $2 AND dek_wrapped IS NULL"
	)))
	.bind(user)
	.bind(was)
	.bind(&now.blob)
	.bind(&now.data_key_fp)
	.bind(wrapped)
	.execute(&mut *conn)
	.await
	.wrap_err_with(|| format!("wrapping a person's {of}"))?;
	Ok(done.rows_affected() == 1)
}

pub(crate) async fn checked(conn: &mut SqliteConnection, user: Uuid, of: Provider, c: &Checked) -> eyre::Result<()> {
	sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE {} SET checked_at = $2, check_error = $3 WHERE user_id = $1", table(of).0)))
		.bind(user)
		.bind(to_db(c.at))
		.bind(&c.error)
		.execute(&mut *conn)
		.await
		.wrap_err_with(|| format!("recording a check of a person's {of}"))?;
	Ok(())
}

/// `false`: none was set.
pub(crate) async fn delete(conn: &mut SqliteConnection, user: Uuid, of: Provider) -> eyre::Result<bool> {
	let done = sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {} WHERE user_id = $1", table(of).0)))
		.bind(user)
		.execute(&mut *conn)
		.await
		.wrap_err_with(|| format!("deleting a person's {of}"))?;
	Ok(done.rows_affected() > 0)
}
