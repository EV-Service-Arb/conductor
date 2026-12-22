//! A person's own API keys: each their bearer as a grant is, outliving every sign-in, held by its level
//! (docs/ARCHITECTURE.md, Agents over MCP). A key is [`PREFIX`] and random hex, answered once; only its hash and last
//! four are kept.

use eyre::WrapErr;
use jiff::{SignedDuration, Timestamp};
use sa_auth::PermissionSet;
use sa_wire::agent::Approval;
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
	Panel,
	oauth::Bearer,
	session::random_token,
	store::{keys, scope},
};

/// What every key starts with: a bearer is looked up as a key or as a grant's token by it.
pub(crate) const PREFIX: &str = "sa_key_";

/// How stale a key's `used_at` may be before a request writes it again.
const USED_EVERY: SignedDuration = SignedDuration::from_secs(60);

/// A live key as its person sees it.
pub struct Key {
	pub id: Uuid,
	pub name: String,
	/// Its last four characters.
	pub tail: String,
	pub approval: Approval,
	pub created_at: Timestamp,
	pub used_at: Option<Timestamp>,
}

/// Why a key ended.
#[derive(Clone, Copy, Debug, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub(crate) enum Revoked {
	Person,
	/// concierge ended every session of the user (`SESSIONS_REVOKED`).
	SessionsRevoked,
}

/// A key its person makes from their own session.
pub struct NewKey<'a> {
	pub user_id: Uuid,
	pub name: &'a str,
	pub approval: Approval,
	/// The making session's own permissions and address, until concierge's scope events tell them.
	pub permissions: &'a PermissionSet,
	pub email_verified: bool,
}

fn key_hash(key: &str) -> [u8; 32] {
	Sha256::new().chain_update(b"sa-panel/api-key/v1/").chain_update(key.as_bytes()).finalize().into()
}

impl Panel {
	/// The key made, and the key itself: never answered again.
	pub async fn make_key(&self, new: NewKey<'_>, now: Timestamp) -> eyre::Result<(Key, Zeroizing<String>)> {
		let secret = Zeroizing::new(format!("{PREFIX}{}", random_token()?));
		let key = Key {
			id: Uuid::now_v7(),
			name: new.name.to_owned(),
			tail: secret[secret.len() - 4..].to_owned(),
			approval: new.approval,
			created_at: now,
			used_at: None,
		};
		let mut tx = self.store.begin_write().await?;
		keys::insert(&mut tx, &key, new.user_id, &key_hash(&secret)).await?;
		scope::seed(&mut tx, new.user_id, new.permissions, new.email_verified).await?;
		tx.commit().await.wrap_err("committing an API key")?;
		Ok((key, secret))
	}

	/// The user's live keys, newest first.
	pub async fn keys_of(&self, user_id: Uuid) -> eyre::Result<Vec<Key>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a user's keys")?;
		keys::live(&mut conn, user_id).await
	}

	/// Sets what a live key of the user's does without asking; `false`: none such.
	pub async fn set_key_approval(&self, user_id: Uuid, id: Uuid, approval: Approval) -> eyre::Result<bool> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a key")?;
		keys::set_approval(&mut conn, user_id, id, approval).await
	}

	/// Revokes a live key of the user's; `false`: none such.
	pub async fn revoke_key(&self, user_id: Uuid, id: Uuid, now: Timestamp) -> eyre::Result<bool> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a key")?;
		keys::revoke(&mut conn, user_id, id, Revoked::Person, now).await
	}

	/// Whom a live key stands for, marked used.
	pub(crate) async fn key_bearer(&self, key: &str, now: Timestamp) -> eyre::Result<Option<Bearer>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a key")?;
		let Some((id, user_id, approval, used_at)) = keys::bearer(&mut conn, &key_hash(key)).await? else {
			return Ok(None);
		};
		if used_at.is_none_or(|at| now.duration_since(at) >= USED_EVERY) {
			keys::used(&mut conn, id, now).await?;
		}
		Ok(Some(Bearer {
			grant: id,
			user_id,
			approval,
			acting_as: None,
		}))
	}
}
