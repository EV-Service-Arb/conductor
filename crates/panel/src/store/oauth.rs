//! MCP clients, their grants, codes and tokens.

use eyre::WrapErr;
use jiff::Timestamp;
use sa_wire::agent::Approval;
use sqlx::SqliteConnection;
use uuid::Uuid;

use super::{from_db, to_db};
use crate::oauth::{Bearer, Connection, Revoked};

pub async fn insert_client(conn: &mut SqliteConnection, client_id: &str, redirect_uris: &[String], name: Option<&str>, now: Timestamp) -> eyre::Result<()> {
	let redirect_uris = serde_json::to_string(redirect_uris).wrap_err("serializing redirect URIs")?;
	sqlx::query("INSERT INTO oauth_clients (client_id, redirect_uris, name, created_at) VALUES ($1, $2, $3, $4)")
		.bind(client_id)
		.bind(&redirect_uris)
		.bind(name)
		.bind(to_db(now))
		.execute(&mut *conn)
		.await
		.wrap_err("registering an MCP client")?;
	Ok(())
}

/// Its redirect URIs (a JSON array) and name.
pub async fn client(conn: &mut SqliteConnection, client_id: &str) -> eyre::Result<Option<(String, Option<String>)>> {
	sqlx::query_as("SELECT redirect_uris, name FROM oauth_clients WHERE client_id = $1")
		.bind(client_id)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("reading an MCP client")
}

pub async fn insert_grant(conn: &mut SqliteConnection, id: Uuid, grant: &crate::oauth::Grant, now: Timestamp) -> eyre::Result<()> {
	sqlx::query("INSERT INTO mcp_grants (id, user_id, client_id, approval, created_at, used_at, acting_as) VALUES ($1, $2, $3, $4, $5, $5, $6)")
		.bind(id)
		.bind(grant.user_id)
		.bind(&grant.client_id)
		.bind(<&str>::from(grant.approval))
		.bind(to_db(now))
		.bind(grant.acting_as)
		.execute(&mut *conn)
		.await
		.wrap_err("making a grant")?;
	Ok(())
}

/// A grant as its tokens need it.
pub struct GrantRow {
	pub user_id: Uuid,
	pub client_id: String,
	pub approval: Approval,
	pub revoked: bool,
}

pub async fn grant(conn: &mut SqliteConnection, id: Uuid) -> eyre::Result<Option<GrantRow>> {
	let row: Option<(Uuid, String, String, Option<i64>)> = sqlx::query_as("SELECT user_id, client_id, approval, revoked_at FROM mcp_grants WHERE id = $1")
		.bind(id)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("reading a grant")?;
	row.map(|(user_id, client_id, approval, revoked_at)| {
		Ok(GrantRow {
			user_id,
			client_id,
			approval: approval.parse().map_err(|e| eyre::eyre!("a grant's approval {approval:?}: {e}"))?,
			revoked: revoked_at.is_some(),
		})
	})
	.transpose()
}

//@codestyle::skip(swappable-args)
pub async fn insert_code(conn: &mut SqliteConnection, code_hash: &[u8], grant: Uuid, redirect_uri: &str, challenge: &str, expires_at: Timestamp) -> eyre::Result<()> {
	sqlx::query("INSERT INTO mcp_codes (code_hash, grant_id, redirect_uri, challenge, expires_at) VALUES ($1, $2, $3, $4, $5)")
		.bind(code_hash)
		.bind(grant)
		.bind(redirect_uri)
		.bind(challenge)
		.bind(to_db(expires_at))
		.execute(&mut *conn)
		.await
		.wrap_err("issuing an MCP code")?;
	Ok(())
}

/// A code as issued.
pub struct CodeRow {
	pub grant_id: Uuid,
	pub redirect_uri: String,
	pub challenge: String,
	pub expires_at: Timestamp,
}

/// Deletes the code and answers it: a code is presented once, whatever comes of it.
pub async fn take_code(conn: &mut SqliteConnection, code_hash: &[u8]) -> eyre::Result<Option<CodeRow>> {
	let row: Option<(Uuid, String, String, i64)> = sqlx::query_as("DELETE FROM mcp_codes WHERE code_hash = $1 RETURNING grant_id, redirect_uri, challenge, expires_at")
		.bind(code_hash)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("redeeming an MCP code")?;
	row.map(|(grant_id, redirect_uri, challenge, expires_at)| {
		Ok(CodeRow {
			grant_id,
			redirect_uri,
			challenge,
			expires_at: from_db(expires_at)?,
		})
	})
	.transpose()
}

pub async fn insert_access(conn: &mut SqliteConnection, hash: &[u8], grant: Uuid, expires_at: Timestamp) -> eyre::Result<()> {
	sqlx::query("INSERT INTO mcp_tokens (hash, grant_id, kind, expires_at) VALUES ($1, $2, 'access', $3)")
		.bind(hash)
		.bind(grant)
		.bind(to_db(expires_at))
		.execute(&mut *conn)
		.await
		.wrap_err("issuing an access token")?;
	Ok(())
}

pub async fn insert_refresh(conn: &mut SqliteConnection, hash: &[u8], grant: Uuid) -> eyre::Result<()> {
	sqlx::query("INSERT INTO mcp_tokens (hash, grant_id, kind) VALUES ($1, $2, 'refresh')")
		.bind(hash)
		.bind(grant)
		.execute(&mut *conn)
		.await
		.wrap_err("issuing a refresh token")?;
	Ok(())
}

/// A refresh token: its grant, and when it was spent, its successor sealed and the key's fingerprint.
pub struct RefreshRow {
	pub grant_id: Uuid,
	pub spent: Option<(Timestamp, Vec<u8>, Vec<u8>)>,
}

pub async fn refresh_token(conn: &mut SqliteConnection, hash: &[u8]) -> eyre::Result<Option<RefreshRow>> {
	type Row = (Uuid, Option<i64>, Option<Vec<u8>>, Option<Vec<u8>>);
	let row: Option<Row> = sqlx::query_as("SELECT grant_id, spent_at, successor_sealed, data_key_fp FROM mcp_tokens WHERE hash = $1 AND kind = 'refresh'")
		.bind(hash)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("reading a refresh token")?;
	row.map(|(grant_id, spent_at, sealed, fp)| {
		let spent = match (spent_at, sealed, fp) {
			(None, None, None) => None,
			(Some(at), Some(sealed), Some(fp)) => Some((from_db(at)?, sealed, fp)),
			_ => eyre::bail!("a refresh token's spent_at, successor and fingerprint are set together"),
		};
		Ok(RefreshRow { grant_id, spent })
	})
	.transpose()
}

pub async fn spend(conn: &mut SqliteConnection, hash: &[u8], now: Timestamp, successor_sealed: &[u8], data_key_fp: &[u8]) -> eyre::Result<()> {
	let spent = sqlx::query("UPDATE mcp_tokens SET spent_at = $2, successor_sealed = $3, data_key_fp = $4 WHERE hash = $1 AND spent_at IS NULL")
		.bind(hash)
		.bind(to_db(now))
		.bind(successor_sealed)
		.bind(data_key_fp)
		.execute(&mut *conn)
		.await
		.wrap_err("spending a refresh token")?
		.rows_affected();
	eyre::ensure!(spent == 1, "a refresh token read unspent in this transaction is spent once");
	Ok(())
}

pub async fn used(conn: &mut SqliteConnection, grant: Uuid, now: Timestamp) -> eyre::Result<()> {
	sqlx::query("UPDATE mcp_grants SET used_at = $2 WHERE id = $1")
		.bind(grant)
		.bind(to_db(now))
		.execute(&mut *conn)
		.await
		.wrap_err("marking a grant used")?;
	Ok(())
}

/// Ends a grant, and every token of it.
pub async fn revoke(conn: &mut SqliteConnection, grant: Uuid, why: Revoked, now: Timestamp) -> eyre::Result<()> {
	sqlx::query("UPDATE mcp_grants SET revoked_at = $2, revoked_why = $3 WHERE id = $1 AND revoked_at IS NULL")
		.bind(grant)
		.bind(to_db(now))
		.bind(<&str>::from(why))
		.execute(&mut *conn)
		.await
		.wrap_err("revoking a grant")?;
	sqlx::query("DELETE FROM mcp_tokens WHERE grant_id = $1")
		.bind(grant)
		.execute(&mut *conn)
		.await
		.wrap_err("dropping a revoked grant's tokens")?;
	Ok(())
}

/// The user's live grants made before `before`.
pub async fn live_before(conn: &mut SqliteConnection, user_id: Uuid, before: Timestamp) -> eyre::Result<Vec<Uuid>> {
	sqlx::query_scalar("SELECT id FROM mcp_grants WHERE user_id = $1 AND created_at < $2 AND revoked_at IS NULL")
		.bind(user_id)
		.bind(to_db(before))
		.fetch_all(&mut *conn)
		.await
		.wrap_err("finding a user's grants")
}

pub async fn owns_live(conn: &mut SqliteConnection, user_id: Uuid, grant: Uuid) -> eyre::Result<bool> {
	sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM mcp_grants WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL)")
		.bind(grant)
		.bind(user_id)
		.fetch_one(&mut *conn)
		.await
		.wrap_err("finding a user's grant")
}

pub async fn bearer(conn: &mut SqliteConnection, hash: &[u8], now: Timestamp) -> eyre::Result<Option<Bearer>> {
	let row: Option<(Uuid, Uuid, String, Option<Uuid>)> = sqlx::query_as(
		"SELECT g.id, g.user_id, g.approval, g.acting_as FROM mcp_tokens t JOIN mcp_grants g ON g.id = t.grant_id \
		 WHERE t.hash = $1 AND t.kind = 'access' AND t.expires_at > $2 AND g.revoked_at IS NULL",
	)
	.bind(hash)
	.bind(to_db(now))
	.fetch_optional(&mut *conn)
	.await
	.wrap_err("reading an access token")?;
	row.map(|(grant, user_id, approval, acting_as)| {
		Ok(Bearer {
			grant,
			user_id,
			approval: approval.parse().map_err(|e| eyre::eyre!("a grant's approval {approval:?}: {e}"))?,
			acting_as,
		})
	})
	.transpose()
}

/// The user's live grants a client holds tokens of, newest first.
pub async fn connections(conn: &mut SqliteConnection, user_id: Uuid) -> eyre::Result<Vec<Connection>> {
	let rows: Vec<(Uuid, Option<String>, String, i64, i64)> = sqlx::query_as(
		"SELECT g.id, c.name, g.approval, g.created_at, g.used_at FROM mcp_grants g JOIN oauth_clients c ON c.client_id = g.client_id \
		 WHERE g.user_id = $1 AND g.revoked_at IS NULL AND EXISTS (SELECT 1 FROM mcp_tokens t WHERE t.grant_id = g.id) \
		 ORDER BY g.created_at DESC",
	)
	.bind(user_id)
	.fetch_all(&mut *conn)
	.await
	.wrap_err("listing a user's grants")?;
	rows.into_iter()
		.map(|(id, client, approval, created, used)| {
			Ok(Connection {
				id,
				client,
				approval: approval.parse().map_err(|e| eyre::eyre!("a grant's approval {approval:?}: {e}"))?,
				connected_at: from_db(created)?,
				used_at: from_db(used)?,
			})
		})
		.collect()
}

pub async fn set_approval(conn: &mut SqliteConnection, user_id: Uuid, grant: Uuid, approval: Approval) -> eyre::Result<bool> {
	Ok(sqlx::query("UPDATE mcp_grants SET approval = $3 WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL")
		.bind(grant)
		.bind(user_id)
		.bind(<&str>::from(approval))
		.execute(&mut *conn)
		.await
		.wrap_err("setting a grant's approval")?
		.rows_affected()
		== 1)
}

/// Drops lapsed codes with the grants nobody redeemed, expired access tokens, and refresh tokens
/// spent before `spent_before`.
pub async fn prune(conn: &mut SqliteConnection, now: Timestamp, spent_before: Timestamp) -> eyre::Result<()> {
	let lapsed: Vec<Uuid> = sqlx::query_scalar("DELETE FROM mcp_codes WHERE expires_at <= $1 RETURNING grant_id")
		.bind(to_db(now))
		.fetch_all(&mut *conn)
		.await
		.wrap_err("pruning lapsed MCP codes")?;
	for grant in lapsed {
		sqlx::query("DELETE FROM mcp_grants WHERE id = $1 AND NOT EXISTS (SELECT 1 FROM mcp_tokens WHERE grant_id = $1)")
			.bind(grant)
			.execute(&mut *conn)
			.await
			.wrap_err("dropping a grant never redeemed")?;
	}
	sqlx::query("DELETE FROM mcp_tokens WHERE (kind = 'access' AND expires_at <= $1) OR (kind = 'refresh' AND spent_at <= $2)")
		.bind(to_db(now))
		.bind(to_db(spent_before))
		.execute(&mut *conn)
		.await
		.wrap_err("pruning spent MCP tokens")?;
	Ok(())
}
