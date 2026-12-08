//! The key the DEKs are wrapped under: Cloud KMS's, which never leaves it, or a local one for development.

use base64::{Engine, prelude::BASE64_STANDARD};
use chacha20poly1305::{
	KeyInit, XChaCha20Poly1305, XNonce,
	aead::{Aead, Payload},
};
use eyre::WrapErr;
use jiff::{SignedDuration, Timestamp};
use sa_wire::custody::Of;
use serde::Deserialize;
use zeroize::Zeroizing;

pub enum Kek {
	Kms(Kms),
	/// Development and tests: a key in this process's memory, refused in production and off loopback.
	Local(Zeroizing<[u8; 32]>),
}
impl Kek {
	pub(crate) async fn wrap(&self, of: &Of, dek: &[u8]) -> eyre::Result<Vec<u8>> {
		match self {
			Self::Kms(kms) => {
				let body = serde_json::json!({ "plaintext": BASE64_STANDARD.encode(dek), "additionalAuthenticatedData": BASE64_STANDARD.encode(of.aad()) });
				let answer = kms.call("encrypt", body).await?.map_err(|said| eyre::eyre!("KMS refused to encrypt: {said}"))?;
				let wrapped = answer["ciphertext"].as_str().ok_or_else(|| eyre::eyre!("KMS encrypted into no ciphertext"))?;
				BASE64_STANDARD.decode(wrapped).wrap_err("KMS's ciphertext is not base64")
			}
			Self::Local(key) => {
				let mut nonce = [0u8; 24];
				getrandom::fill(&mut nonce).wrap_err("the OS random source")?;
				let ct = cipher(key)
					.encrypt(&XNonce::from(nonce), Payload { msg: dek, aad: &of.aad() })
					.map_err(|_| eyre::eyre!("encryption failed"))?;
				Ok([nonce.as_slice(), &ct].concat())
			}
		}
	}

	/// `None`: it was not wrapped for `of`.
	pub(crate) async fn unwrap(&self, of: &Of, wrapped: &[u8]) -> eyre::Result<Option<Zeroizing<Vec<u8>>>> {
		match self {
			Self::Kms(kms) => {
				let body = serde_json::json!({ "ciphertext": BASE64_STANDARD.encode(wrapped), "additionalAuthenticatedData": BASE64_STANDARD.encode(of.aad()) });
				let Ok(answer) = kms.call("decrypt", body).await? else { return Ok(None) };
				let dek = answer["plaintext"].as_str().ok_or_else(|| eyre::eyre!("KMS decrypted into no plaintext"))?;
				Ok(Some(Zeroizing::new(BASE64_STANDARD.decode(dek).wrap_err("KMS's plaintext is not base64")?)))
			}
			Self::Local(key) => {
				if wrapped.len() < 24 {
					return Ok(None);
				}
				let (nonce, ct) = wrapped.split_at(24);
				let nonce: [u8; 24] = nonce.try_into().expect("split at 24");
				Ok(cipher(key).decrypt(&XNonce::from(nonce), Payload { msg: ct, aad: &of.aad() }).ok().map(Zeroizing::new)) // a tag that does not check is not this person's
			}
		}
	}
}

/// A Cloud KMS key, asked as the service account custody runs as.
pub struct Kms {
	/// `projects/…/locations/…/keyRings/…/cryptoKeys/…`.
	key: String,
	client: reqwest::Client,
	token: tokio::sync::Mutex<Option<(String, Timestamp)>>,
}
impl Kms {
	pub fn new(key: String) -> Self {
		Self {
			key,
			client: reqwest::Client::new(),
			token: tokio::sync::Mutex::default(),
		}
	}

	/// The metadata server's token for custody's service account, renewed a minute before it lapses.
	async fn token(&self) -> eyre::Result<String> {
		#[derive(Deserialize)]
		struct Token {
			access_token: String,
			expires_in: i64,
		}
		let mut held = self.token.lock().await;
		if let Some((token, until)) = held.as_ref()
			&& Timestamp::now() < *until
		{
			return Ok(token.clone());
		}
		let t: Token = self
			.client
			.get("http://metadata.google.internal/computeMetadata/v1/instance/service-accounts/default/token")
			.header("Metadata-Flavor", "Google")
			.send()
			.await
			.wrap_err("the metadata server")?
			.error_for_status()
			.wrap_err("the metadata server's token")?
			.json()
			.await
			.wrap_err("the metadata server's token")?;
		*held = Some((t.access_token.clone(), Timestamp::now() + SignedDuration::from_secs(t.expires_in - 60)));
		Ok(t.access_token)
	}

	async fn call(&self, op: &str, body: serde_json::Value) -> eyre::Result<Result<serde_json::Value, String>> {
		let r = self
			.client
			.post(format!("https://cloudkms.googleapis.com/v1/{}:{op}", self.key))
			.bearer_auth(self.token().await?)
			.json(&body)
			.send()
			.await
			.wrap_err_with(|| format!("KMS {op}"))?;
		let status = r.status();
		let body: serde_json::Value = r.json().await.wrap_err_with(|| format!("KMS {op}'s answer"))?;
		match status.as_u16() {
			200 => Ok(Ok(body)),
			400 => Ok(Err(body["error"].to_string())), // what KMS answers a ciphertext or associated data not its own
			_ => eyre::bail!("KMS {op}: {status} {body}"),
		}
	}
}

fn cipher(key: &[u8; 32]) -> XChaCha20Poly1305 {
	XChaCha20Poly1305::new(key.into())
}
