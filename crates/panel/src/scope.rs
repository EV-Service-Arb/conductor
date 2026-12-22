//! What concierge says of each person of the sa scope, followed from its streams with the
//! conductor's client credential (`ScopeEvents`, `UserEvents`), so a grant's caller is known
//! without a session of theirs: their permissions, their address verified, suspended or not. A
//! page and its cursor move in one transaction; each part of a row moves only past the sequence it
//! holds.

use eyre::WrapErr;
use jiff::Timestamp;
use sa_auth::PermissionSet;
use uuid::Uuid;

use crate::{
	Panel,
	oauth::Revoked,
	store::{keys, oauth, scope},
};

/// One of concierge's streams.
#[derive(Clone, Copy, Debug, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum Stream {
	ScopeEvents,
	UserLifecycle,
}

/// What the scope's stream tells of a person.
pub enum Told {
	/// Their key on banking (`auth_subject`), as an event of theirs carries it.
	Subject { user_id: Uuid, auth_subject: String },
	/// Their whole concrete set of sa permissions.
	Grants { user_id: Uuid, sequence: i64, permissions: Vec<String> },
	/// They joined the scope: their lifecycle as of `lifecycle_sequence`.
	Joined {
		user_id: Uuid,
		lifecycle_sequence: i64,
		active: bool,
		email_verified: bool,
	},
}

/// What the lifecycle stream tells of a person.
pub struct Lifecycle {
	pub user_id: Uuid,
	pub sequence: i64,
	pub occurred_at: Timestamp,
	pub change: Change,
}

pub enum Change {
	Suspended,
	Reinstated,
	/// Every session of theirs ended: their grants and keys made before it go too.
	SessionsRevoked,
	/// Nothing a grant reads.
	Other,
}

/// A person as a grant's caller is.
pub struct Standing {
	pub permissions: PermissionSet,
	pub email_verified: bool,
	pub suspended: bool,
}

impl Panel {
	pub async fn concierge_cursor(&self, stream: Stream) -> eyre::Result<i64> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a concierge cursor")?;
		scope::cursor(&mut conn, stream).await
	}

	/// Applies a page of the scope's stream, the cursor moved to `next` with it.
	pub async fn apply_scope(&self, page: &[Told], next: i64) -> eyre::Result<()> {
		let mut tx = self.store.begin_write().await?;
		for told in page {
			match told {
				Told::Grants { user_id, sequence, permissions } => {
					if let Some(stray) = permissions.iter().find(|p| !p.starts_with("sa:")) {
						eyre::bail!("concierge told {user_id} holds `{stray}`, outside the sa namespace");
					}
					scope::grants(&mut tx, *user_id, *sequence, permissions).await?;
				}
				Told::Joined {
					user_id,
					lifecycle_sequence,
					active,
					email_verified,
				} => {
					scope::lifecycle(&mut tx, *user_id, *lifecycle_sequence, !active, Some(*email_verified)).await?;
				}
				Told::Subject { user_id, auth_subject } => scope::subject(&mut tx, *user_id, auth_subject).await?,
			}
		}
		scope::set_cursor(&mut tx, Stream::ScopeEvents, next).await?;
		tx.commit().await.wrap_err("committing a page of scope events")
	}

	/// Applies a page of the lifecycle stream, the cursor moved to `next` with it.
	pub async fn apply_lifecycle(&self, page: &[Lifecycle], next: i64) -> eyre::Result<()> {
		let mut tx = self.store.begin_write().await?;
		for l in page {
			let suspended = match l.change {
				Change::Suspended => true,
				Change::Reinstated => false,
				Change::SessionsRevoked | Change::Other => scope::suspended(&mut tx, l.user_id).await?,
			};
			let applied = scope::lifecycle(&mut tx, l.user_id, l.sequence, suspended, None).await?;
			if applied && matches!(l.change, Change::SessionsRevoked) {
				for grant in oauth::live_before(&mut tx, l.user_id, l.occurred_at).await? {
					oauth::revoke(&mut tx, grant, Revoked::SessionsRevoked, l.occurred_at).await?;
					tracing::info!(user_id = %l.user_id, %grant, "concierge ended every session: a grant revoked");
				}
				for key in keys::revoke_before(&mut tx, l.user_id, l.occurred_at, crate::keys::Revoked::SessionsRevoked).await? {
					tracing::info!(user_id = %l.user_id, %key, "concierge ended every session: an API key revoked");
				}
			}
		}
		scope::set_cursor(&mut tx, Stream::UserLifecycle, next).await?;
		tx.commit().await.wrap_err("committing a page of lifecycle events")
	}

	/// The person as the streams (or their grant's seed) tell them; `None`: not told at all.
	pub async fn standing(&self, user_id: Uuid) -> eyre::Result<Option<Standing>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a user's standing")?;
		scope::standing(&mut conn, user_id).await
	}
}
