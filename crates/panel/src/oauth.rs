//! MCP clients (RFC 7591) and what a user's consent grants one: a grant of the conductor's own,
//! outliving every sign-in, until its user revokes it or concierge withdraws it
//! (docs/ARCHITECTURE.md, Agents over MCP). Its tokens are random, stored as hashes:
//!
//! ```text
//! consent ─▶ grant + code (60 s, once) ─▶ access (1 h) + refresh
//! refresh ─▶ spent, its successor pair answered again within REFRESH_GRACE ─▶ presented later: the grant revoked
//! ```

use eyre::WrapErr;
use jiff::{SignedDuration, Timestamp};
use sa_auth::PermissionSet;
use sa_wire::agent::Approval;
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
	Panel,
	session::{pkce_challenge, random_token},
	store::{begin_write, oauth, scope},
};

/// How long a code waits for its client: it is presented at once, from the redirect.
pub const CODE_TTL: SignedDuration = SignedDuration::from_secs(60);

/// How long an access token is good for.
pub const ACCESS_TTL: SignedDuration = SignedDuration::from_hours(1);

/// How long a spent refresh token still answers with the pair it was spent for: a client whose
/// answer was lost asks again.
pub const REFRESH_GRACE: SignedDuration = SignedDuration::from_secs(60);

/// How long a spent refresh token is kept, so that presenting it again revokes its grant.
pub const REUSE_WATCH: SignedDuration = SignedDuration::from_hours(24 * 30);

/// What a user consented to on the consent page.
pub struct Grant {
	pub user_id: Uuid,
	pub client_id: String,
	pub redirect_uri: String,
	/// The client's PKCE challenge (S256).
	pub challenge: String,
	/// What the user lets the client do without asking them first.
	pub approval: Approval,
	/// The consenting session's own permissions and address, until concierge's scope events tell them.
	pub permissions: PermissionSet,
	pub email_verified: bool,
	/// A replica grant's subject: the account its tokens act in; `None`: an MCP client's.
	pub acting_as: Option<Uuid>,
}

/// A registered client.
pub struct Client {
	pub redirect_uris: Vec<String>,
	pub name: Option<String>,
}

/// A client's token request (RFC 6749 §4.1.3), with its PKCE verifier.
pub struct TokenRequest<'a> {
	pub code: &'a str,
	pub client_id: &'a str,
	pub redirect_uri: &'a str,
	pub verifier: &'a str,
}

/// What a token endpoint hands a client.
pub struct Pair {
	pub access: Zeroizing<String>,
	pub refresh: Zeroizing<String>,
	pub access_expires_at: Timestamp,
	pub approval: Approval,
}

/// Whom an access token or a key stands for.
#[derive(Clone, Copy, Debug)]
pub struct Bearer {
	/// The grant's id, or the key's.
	pub grant: Uuid,
	pub user_id: Uuid,
	pub approval: Approval,
	pub acting_as: Option<Uuid>,
}

/// A grant as its user sees it.
pub struct Connection {
	pub id: Uuid,
	/// The name the client registered under.
	pub client: Option<String>,
	pub approval: Approval,
	pub connected_at: Timestamp,
	pub used_at: Timestamp,
}

/// Why a grant ended.
#[derive(Clone, Copy, Debug, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum Revoked {
	/// Its user, from their account page.
	Person,
	/// A refresh token presented again past its grace: it was copied.
	Reused,
	/// Its code presented wrong.
	Code,
	/// concierge ended every session of the user (`SESSIONS_REVOKED`).
	SessionsRevoked,
}

//@codestyle::skip(swappable-args)
fn hashed(domain: &str, token: &str) -> [u8; 32] {
	Sha256::new().chain_update(domain.as_bytes()).chain_update(token.as_bytes()).finalize().into()
}

fn code_hash(code: &str) -> [u8; 32] {
	hashed("sa-panel/oauth-code/v2/", code)
}

pub(crate) fn token_hash(token: &str) -> [u8; 32] {
	hashed("sa-panel/session/v1/", token) // an MCP session's id, carried over as its grant's access token, was hashed so
}

fn successor_aad(hash: &[u8; 32]) -> Vec<u8> {
	[b"sa-panel/mcp-successor/v1/".as_slice(), hash].concat()
}

impl Panel {
	/// Its client id.
	pub async fn register_client(&self, redirect_uris: &[String], name: Option<&str>, now: Timestamp) -> eyre::Result<String> {
		let id = random_token()?;
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for an MCP client")?;
		oauth::insert_client(&mut conn, &id, redirect_uris, name, now).await?;
		Ok(id)
	}

	pub async fn client(&self, client_id: &str) -> eyre::Result<Option<Client>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for an MCP client")?;
		let Some((uris, name)) = oauth::client(&mut conn, client_id).await? else {
			return Ok(None);
		};
		let redirect_uris = serde_json::from_str(&uris).wrap_err("a client's redirect URIs")?;
		Ok(Some(Client { redirect_uris, name }))
	}

	/// Makes the grant the user consented to; the code that redeems it.
	pub async fn grant(&self, grant: &Grant, now: Timestamp) -> eyre::Result<String> {
		let code = random_token()?;
		let id = Uuid::now_v7();
		let mut tx = self.store.begin_write().await?;
		oauth::prune(&mut tx, now, now - REUSE_WATCH).await?;
		oauth::insert_grant(&mut tx, id, grant, now).await?;
		oauth::insert_code(&mut tx, &code_hash(&code), id, &grant.redirect_uri, &grant.challenge, now + CODE_TTL).await?;
		scope::seed(&mut tx, grant.user_id, &grant.permissions, grant.email_verified).await?;
		tx.commit().await.wrap_err("committing a grant")?;
		Ok(code)
	}

	/// The pair `code` hands `client_id`, when its redirect URI and verifier are the code's and its
	/// minute has not passed. The code is spent whatever the answer; one presented wrong revokes its grant.
	pub async fn redeem(&self, request: TokenRequest<'_>, now: Timestamp) -> eyre::Result<Option<Pair>> {
		let TokenRequest {
			code,
			client_id,
			redirect_uri,
			verifier,
		} = request;
		let mut tx = self.store.begin_write().await?;
		let Some(row) = oauth::take_code(&mut tx, &code_hash(code)).await? else {
			return Ok(None);
		};
		let grant = oauth::grant(&mut tx, row.grant_id).await?.ok_or_else(|| eyre::eyre!("a code names its grant"))?;
		let right = row.expires_at > now && row.redirect_uri == redirect_uri && pkce_challenge(verifier) == row.challenge && grant.client_id == client_id;
		if !right || grant.revoked {
			oauth::revoke(&mut tx, row.grant_id, Revoked::Code, now).await?;
			tx.commit().await.wrap_err("committing a code presented wrong")?;
			return Ok(None);
		}
		let pair = self.issue(&mut tx, row.grant_id, grant.approval, now).await?;
		tx.commit().await.wrap_err("committing a code redeemed")?;
		Ok(Some(pair))
	}

	//@codestyle::skip(swappable-args)
	/// The pair a refresh token of `client_id`'s rotates to. `None`: not one, its grant revoked,
	/// or presented again past its grace, which revokes the grant.
	pub async fn refresh(&self, client_id: &str, refresh: &str, now: Timestamp) -> eyre::Result<Option<Pair>> {
		let hash = token_hash(refresh);
		let mut tx = self.store.begin_write().await?;
		let Some(token) = oauth::refresh_token(&mut tx, &hash).await? else {
			return Ok(None);
		};
		let grant = oauth::grant(&mut tx, token.grant_id).await?.ok_or_else(|| eyre::eyre!("a token names its grant"))?;
		if grant.revoked || grant.client_id != client_id {
			return Ok(None);
		}
		let pair = match token.spent {
			None => {
				let pair = self.issue(&mut tx, token.grant_id, grant.approval, now).await?;
				let plain = Zeroizing::new(serde_json::json!([*pair.access, *pair.refresh, pair.access_expires_at.as_microsecond()]).to_string());
				let sealed = self.key.seal(&successor_aad(&hash), plain.as_bytes())?;
				oauth::spend(&mut tx, &hash, now, &sealed, &self.key.fingerprint()).await?;
				pair
			}
			Some((at, sealed, fp)) if now - REFRESH_GRACE < at => {
				eyre::ensure!(fp == self.key.fingerprint(), "a successor was sealed under another PANEL_DATA_KEY");
				let plain = self.key.open(&successor_aad(&hash), &sealed)?;
				let (access, refresh, expires): (String, String, i64) = serde_json::from_slice(&plain).wrap_err("a sealed successor")?;
				Pair {
					access: Zeroizing::new(access),
					refresh: Zeroizing::new(refresh),
					access_expires_at: Timestamp::from_microsecond(expires).wrap_err("a sealed successor's expiry")?,
					approval: grant.approval,
				}
			}
			Some(_) => {
				tracing::warn!(grant = %token.grant_id, user_id = %grant.user_id, "a refresh token presented past its grace: the grant revoked");
				oauth::revoke(&mut tx, token.grant_id, Revoked::Reused, now).await?;
				tx.commit().await.wrap_err("committing a reused refresh token")?;
				return Ok(None);
			}
		};
		oauth::used(&mut tx, token.grant_id, now).await?;
		tx.commit().await.wrap_err("committing a refresh")?;
		Ok(Some(pair))
	}

	async fn issue(&self, conn: &mut sqlx::SqliteConnection, grant: Uuid, approval: Approval, now: Timestamp) -> eyre::Result<Pair> {
		oauth::prune(conn, now, now - REUSE_WATCH).await?;
		let pair = Pair {
			access: Zeroizing::new(random_token()?),
			refresh: Zeroizing::new(random_token()?),
			access_expires_at: now + ACCESS_TTL,
			approval,
		};
		oauth::insert_access(conn, &token_hash(&pair.access), grant, pair.access_expires_at).await?;
		oauth::insert_refresh(conn, &token_hash(&pair.refresh), grant).await?;
		Ok(pair)
	}

	/// Whom a bearer stands for: a key of a person's, or a grant's access token, while both live.
	pub async fn bearer(&self, access: &str, now: Timestamp) -> eyre::Result<Option<Bearer>> {
		if access.starts_with(crate::keys::PREFIX) {
			return self.key_bearer(access, now).await;
		}
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a bearer")?;
		oauth::bearer(&mut conn, &token_hash(access), now).await
	}

	/// The user's live grants, newest first.
	pub async fn grants_of(&self, user_id: Uuid) -> eyre::Result<Vec<Connection>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a user's grants")?;
		oauth::connections(&mut conn, user_id).await
	}

	/// Sets what a live grant of the user's does without asking; `false`: none such.
	pub async fn set_approval(&self, user_id: Uuid, grant: Uuid, approval: Approval) -> eyre::Result<bool> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a grant")?;
		oauth::set_approval(&mut conn, user_id, grant, approval).await
	}

	/// Revokes a live grant of the user's, its tokens with it; `false`: none such.
	pub async fn revoke_grant(&self, user_id: Uuid, grant: Uuid, now: Timestamp) -> eyre::Result<bool> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a grant")?;
		let mut tx = begin_write(&mut conn).await?;
		if !oauth::owns_live(&mut tx, user_id, grant).await? {
			return Ok(false);
		}
		oauth::revoke(&mut tx, grant, Revoked::Person, now).await?;
		tx.commit().await.wrap_err("committing a revoked grant")?;
		Ok(true)
	}
}
