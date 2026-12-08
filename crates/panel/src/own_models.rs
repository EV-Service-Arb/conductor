//! A person's own Claude and OpenAI key: what their answers run on, each proved by the conductor before it is
//! stored, under a key of its own (a DEK) that custody wraps (docs/ARCHITECTURE.md, Custody), then sealed; opened
//! for one call, and never read back out but to ask on.

use eyre::WrapErr;
use jiff::Timestamp;
use sa_core::prices::Provider;
pub use sa_wire::custody::Purpose;
use sa_wire::custody::{Credential, Of};
use uuid::Uuid;
use zeroize::Zeroizing;

pub use crate::store::own_models::{Claude, OpenAi};
use crate::{
	Panel, Refused,
	custody::Custody,
	seal::{DataKey, user_claude_aad, user_openai_aad},
	store::{
		connections::{Checked, Sealed},
		own_models::{self as db, Held},
	},
};

const NO_CUSTODY: &str = "Own models are not connected here: custody is not configured.";

/// A credential of a person's, to ask its provider on: in the clear for one call.
pub struct Own {
	pub provider: Provider,
	pub secret: Zeroizing<String>,
	/// Its provider refused it, last it was asked.
	pub refused: bool,
}

/// What a person's answers may run on.
pub enum Owned {
	/// They connected none of their own.
	None,
	Theirs(Vec<Own>),
	/// They did, and custody gives no key now: why, as they are told.
	NotNow(String),
}

fn aad(of: Provider, user: Uuid) -> Vec<u8> {
	match of {
		Provider::Claude => user_claude_aad(user),
		Provider::OpenAi => user_openai_aad(user),
	}
}

fn of(provider: Provider, user: Uuid) -> Of {
	let credential = match provider {
		Provider::Claude => Credential::Claude,
		Provider::OpenAi => Credential::OpenAi,
	};
	Of { user, credential }
}

impl Panel {
	pub async fn claude(&self, user: Uuid) -> eyre::Result<Option<Claude>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a person's Claude")?;
		Ok(db::claude(&mut conn, user).await?.map(|(c, _)| c))
	}

	pub async fn openai(&self, user: Uuid) -> eyre::Result<Option<OpenAi>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a person's OpenAI key")?;
		Ok(db::openai(&mut conn, user).await?.map(|(o, _)| o))
	}

	/// What the user connected, in the order asked, and whether its provider refused it: nothing opened.
	pub async fn own_listed(&self, user: Uuid) -> eyre::Result<Vec<(Provider, bool)>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a person's own models")?;
		let claude = db::claude(&mut conn, user).await?.map(|(c, _)| (Provider::Claude, c.checked.error.is_some()));
		let openai = db::openai(&mut conn, user).await?.map(|(o, _)| (Provider::OpenAi, o.checked.error.is_some()));
		Ok(claude.into_iter().chain(openai).collect())
	}

	/// What the user's answers run on, in the order asked, each opened through custody for `purpose`.
	pub async fn own_models(&self, user: Uuid, purpose: Purpose) -> eyre::Result<Owned> {
		let held = {
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a person's own models")?;
			let claude = db::claude(&mut conn, user).await?.map(|(c, h)| (Provider::Claude, c.checked.error.is_some(), h));
			let openai = db::openai(&mut conn, user).await?.map(|(o, h)| (Provider::OpenAi, o.checked.error.is_some(), h));
			claude.into_iter().chain(openai).collect::<Vec<_>>()
		};
		if held.is_empty() {
			return Ok(Owned::None);
		}
		let Some(custody) = &self.custody else { return Ok(Owned::NotNow(NO_CUSTODY.to_owned())) };
		let mut own = Vec::with_capacity(held.len());
		for (provider, refused, held) in held {
			let secret = match self.open(custody, user, provider, held, purpose).await? {
				Ok(secret) => secret,
				Err(not_now) => return Ok(Owned::NotNow(not_now.to_string())),
			};
			own.push(Own { provider, secret, refused });
		}
		Ok(Owned::Theirs(own))
	}

	async fn open(&self, custody: &Custody, user: Uuid, provider: Provider, held: Held, purpose: Purpose) -> eyre::Result<Result<Zeroizing<String>, crate::custody::NotNow>> {
		let held = match held.wrapped {
			Some(_) => held,
			None => self.wrap_held(custody, user, provider, held).await?,
		};
		let wrapped = held.wrapped.as_deref().expect("wrapped just above");
		let aad = aad(provider, user);
		let inner = self.open_outer(&aad, &held.sealed)?;
		let dek = match custody.unwrap(of(provider, user), purpose, wrapped).await? {
			Ok(dek) => dek,
			Err(not_now) => return Ok(Err(not_now)),
		};
		let open = DataKey::of_bytes(dek)
			.open(&aad, &inner)
			.wrap_err_with(|| format!("a person's {provider} does not open under the DEK custody gave"))?;
		Ok(Ok(Zeroizing::new(String::from_utf8(open.to_vec()).wrap_err("a person's credential is not UTF-8")?)))
	}

	fn open_outer(&self, aad: &[u8], sealed: &Sealed) -> eyre::Result<Zeroizing<Vec<u8>>> {
		eyre::ensure!(sealed.data_key_fp == self.key.fingerprint(), "a person's credential was sealed under another PANEL_DATA_KEY");
		Ok(self.key.open(aad, &sealed.blob)?)
	}

	/// `secret` under a fresh DEK, wrapped by custody, then sealed.
	async fn seal_own(&self, custody: &Custody, user: Uuid, provider: Provider, secret: &str) -> eyre::Result<(Sealed, Vec<u8>)> {
		let aad = aad(provider, user);
		let dek = DataKey::random()?;
		let wrapped = custody.wrap(of(provider, user), &dek).await?;
		let inner = DataKey::of_bytes(dek).seal(&aad, secret.as_bytes())?;
		let sealed = Sealed {
			blob: self.key.seal(&aad, &inner)?,
			data_key_fp: self.key.fingerprint().to_vec(),
		};
		Ok((sealed, wrapped))
	}

	/// One under the data key alone, wrapped now; another's wrap of it since, as it stands.
	async fn wrap_held(&self, custody: &Custody, user: Uuid, provider: Provider, held: Held) -> eyre::Result<Held> {
		let aad = aad(provider, user);
		let secret = Zeroizing::new(String::from_utf8(self.open_outer(&aad, &held.sealed)?.to_vec()).wrap_err("a person's credential is not UTF-8")?);
		let (sealed, wrapped) = self.seal_own(custody, user, provider, &secret).await?;
		let mut tx = self.store.begin_write().await?;
		let done = db::wrapped(&mut tx, user, provider, &held.sealed.blob, &sealed, &wrapped).await?;
		let now = match provider {
			Provider::Claude => db::claude(&mut tx, user).await?.map(|(_, h)| h),
			Provider::OpenAi => db::openai(&mut tx, user).await?.map(|(_, h)| h),
		};
		tx.commit().await.wrap_err("committing a person's credential wrapped")?;
		if done {
			tracing::info!(user_id = %user, %provider, "a person's credential wrapped by custody");
		}
		let now = now.ok_or_else(|| eyre::eyre!("a person's {provider} was removed while it was wrapped"))?;
		eyre::ensure!(now.wrapped.is_some(), "a person's {provider}, just wrapped, is not");
		Ok(now)
	}

	/// Every credential still under the data key alone, wrapped: how many.
	pub async fn wrap_own_models(&self) -> eyre::Result<usize> {
		let Some(custody) = &self.custody else { return Ok(0) }; // development without custody: none of them opens either
		let unwrapped = {
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection for the credentials to wrap")?;
			db::unwrapped(&mut conn).await?
		};
		for &(user, provider) in &unwrapped {
			let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a credential to wrap")?;
			let held = match provider {
				Provider::Claude => db::claude(&mut conn, user).await?.map(|(_, h)| h),
				Provider::OpenAi => db::openai(&mut conn, user).await?.map(|(_, h)| h),
			};
			drop(conn);
			if let Some(held) = held.filter(|h| h.wrapped.is_none()) {
				self.wrap_held(custody, user, provider, held).await?;
			}
		}
		Ok(unwrapped.len())
	}

	/// The user's Claude, once Claude took `token`.
	pub async fn set_claude(&self, user: Uuid, token: &str, expires_at: Timestamp, now: Timestamp) -> eyre::Result<Result<Claude, Refused>> {
		let Some(custody) = &self.custody else {
			return Ok(Err(Refused::Unavailable(NO_CUSTODY.to_owned())));
		};
		let (sealed, wrapped) = self.seal_own(custody, user, Provider::Claude, token).await?;
		let mut tx = self.store.begin_write().await?;
		db::set_claude(&mut tx, user, &sealed, &wrapped, expires_at, now).await?;
		tx.commit().await.wrap_err("committing a person's Claude")?;
		Ok(Ok(self.claude(user).await?.ok_or_else(|| eyre::eyre!("a person's Claude, just written, is gone"))?))
	}

	/// The user's OpenAI key, once OpenAI took it.
	pub async fn set_openai(&self, user: Uuid, key: &str, now: Timestamp) -> eyre::Result<Result<OpenAi, Refused>> {
		let Some(custody) = &self.custody else {
			return Ok(Err(Refused::Unavailable(NO_CUSTODY.to_owned())));
		};
		let (sealed, wrapped) = self.seal_own(custody, user, Provider::OpenAi, key).await?;
		let mut tx = self.store.begin_write().await?;
		db::set_openai(&mut tx, user, &key[key.len() - 4..], &sealed, &wrapped, now).await?;
		tx.commit().await.wrap_err("committing a person's OpenAI key")?;
		Ok(Ok(self.openai(user).await?.ok_or_else(|| eyre::eyre!("a person's OpenAI key, just written, is gone"))?))
	}

	/// The provider refused the user's credential: what it said.
	pub async fn own_model_refused(&self, user: Uuid, of: Provider, said: String, now: Timestamp) -> eyre::Result<()> {
		let mut tx = self.store.begin_write().await?;
		db::checked(&mut tx, user, of, &Checked { at: now, error: Some(said) }).await?;
		tx.commit().await.wrap_err("committing a refused credential")
	}

	pub async fn remove_own_model(&self, user: Uuid, of: Provider) -> eyre::Result<Result<(), Refused>> {
		let mut tx = self.store.begin_write().await?;
		if !db::delete(&mut tx, user, of).await? {
			return Ok(Err(Refused::NotFound));
		}
		tx.commit().await.wrap_err("committing a person's own model removed")?;
		Ok(Ok(()))
	}
}
