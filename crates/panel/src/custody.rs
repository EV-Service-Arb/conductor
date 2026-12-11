//! Custody's client (docs/ARCHITECTURE.md, Custody): a credential's own key wrapped there, and unwrapped for
//! one call, as the conductor's workload. The conductor holds no key that opens a person's credential.

use std::path::PathBuf;

use base64::{Engine, prelude::BASE64_STANDARD};
use eyre::WrapErr;
use jiff::{SignedDuration, Timestamp};
use sa_wire::custody::{Dek, Of, Purpose, Unwrap, Wrap, Wrapped};
use serde::Deserialize;
use uuid::Uuid;
use zeroize::Zeroizing;

pub struct Custody {
	/// Cloud Run's URL, the ID token's audience; a loopback one in development.
	url: String,
	client: reqwest::Client,
	/// `None`: development's custody on loopback, which asks no one who calls.
	identity: Option<Identity>,
}
impl Custody {
	pub fn new(url: String, identity: Option<Identity>) -> Self {
		let _ = rustls::crypto::ring::default_provider().install_default(); //IGNORED_ERROR: Err is "a provider is already installed", which is all reqwest needs
		Self {
			url: url.trim_end_matches('/').to_owned(),
			client: reqwest::Client::builder()
				.timeout(std::time::Duration::from_secs(15))
				.build()
				.expect("the TLS backend initialises at boot"),
			identity,
		}
	}

	/// Custody answers, to this workload.
	pub async fn check(&self) -> eyre::Result<()> {
		let r = self.authorized(self.client.get(format!("{}/health", self.url))).await?.send().await.wrap_err("custody")?;
		eyre::ensure!(r.status().is_success(), "custody answered {}", r.status());
		Ok(())
	}

	pub(crate) async fn wrap(&self, of: Of, dek: &[u8; 32]) -> eyre::Result<Vec<u8>> {
		let body = Wrap {
			of,
			dek: BASE64_STANDARD.encode(dek),
		};
		let r = self
			.authorized(self.client.post(format!("{}/wrap", self.url)).json(&body))
			.await?
			.send()
			.await
			.wrap_err("custody's wrap")?;
		eyre::ensure!(r.status().is_success(), "custody's wrap answered {}", r.status());
		let w: Wrapped = r.json().await.wrap_err("custody's wrap")?;
		BASE64_STANDARD.decode(w.wrapped).wrap_err("custody's wrap is not base64")
	}

	pub(crate) async fn unwrap(&self, of: Of, purpose: Purpose, wrapped: &[u8]) -> eyre::Result<Result<Zeroizing<[u8; 32]>, NotNow>> {
		let request = Uuid::now_v7();
		let body = Unwrap {
			of,
			purpose,
			request,
			wrapped: BASE64_STANDARD.encode(wrapped),
		};
		let sent = match self.authorized(self.client.post(format!("{}/unwrap", self.url)).json(&body)).await {
			Ok(r) => r.send().await,
			Err(e) => {
				tracing::warn!(error = format!("{e:#}"), "no identity for custody");
				return Ok(Err(NotNow("Your own models cannot be reached now: try again in a minute.".to_owned())));
			}
		};
		let r = match sent {
			Ok(r) => r,
			Err(e) => {
				tracing::warn!(error = %e, "custody does not answer");
				return Ok(Err(NotNow("Your own models cannot be reached now: try again in a minute.".to_owned())));
			}
		};
		tracing::info!(user_id = %of.user, credential = %of.credential, %purpose, %request, status = r.status().as_u16(), "a credential's key asked of custody");
		match r.status().as_u16() {
			200 => {}
			429 => return Ok(Err(NotNow("Your own models are asked more than custody lets through: try again in a minute.".to_owned()))),
			s if s >= 500 => return Ok(Err(NotNow("Your own models cannot be reached now: try again in a minute.".to_owned()))),
			s => eyre::bail!("custody refused to unwrap {of:?}'s key: {s}"),
		}
		let d: Dek = r.json().await.wrap_err("custody's unwrap")?;
		let dek = Zeroizing::new(BASE64_STANDARD.decode(&d.dek).wrap_err("custody's dek is not base64")?);
		Ok(Ok(Zeroizing::new(dek.as_slice().try_into().wrap_err("custody's dek is not 32 bytes")?)))
	}

	async fn authorized(&self, r: reqwest::RequestBuilder) -> eyre::Result<reqwest::RequestBuilder> {
		Ok(match &self.identity {
			Some(i) => r.bearer_auth(self.id_token(i).await?.as_str()),
			None => r,
		})
	}

	/// Held until ten minutes before its hour is up.
	async fn id_token(&self, i: &Identity) -> eyre::Result<Zeroizing<String>> {
		#[derive(Deserialize)]
		struct Access {
			access_token: String,
		}
		#[derive(Deserialize)]
		struct Id {
			token: String,
		}
		let mut held = i.held.lock().await;
		if let Some((token, until)) = held.as_ref()
			&& Timestamp::now() < *until
		{
			return Ok(Zeroizing::new(token.clone()));
		}
		let projected = Zeroizing::new(
			tokio::fs::read_to_string(&i.token_file)
				.await
				.wrap_err_with(|| format!("the projected token {}", i.token_file.display()))?,
		);
		let access: Access = self
			.client
			.post("https://sts.googleapis.com/v1/token")
			.json(&serde_json::json!({
				"grantType": "urn:ietf:params:oauth:grant-type:token-exchange",
				"audience": format!("//iam.googleapis.com/{}", i.provider),
				"scope": "https://www.googleapis.com/auth/cloud-platform",
				"requestedTokenType": "urn:ietf:params:oauth:token-type:access_token",
				"subjectToken": projected.trim(),
				"subjectTokenType": "urn:ietf:params:oauth:token-type:jwt",
			}))
			.send()
			.await
			.wrap_err("Google's STS")?
			.error_for_status()
			.wrap_err("Google's STS refused the projected token")?
			.json()
			.await
			.wrap_err("Google's STS's answer")?;
		let access = Zeroizing::new(access.access_token);
		let id: Id = self
			.client
			.post(format!("https://iamcredentials.googleapis.com/v1/projects/-/serviceAccounts/{}:generateIdToken", i.caller))
			.bearer_auth(access.as_str())
			.json(&serde_json::json!({ "audience": self.url, "includeEmail": true }))
			.send()
			.await
			.wrap_err("IAM credentials")?
			.error_for_status()
			.wrap_err("IAM credentials refused an ID token")?
			.json()
			.await
			.wrap_err("IAM credentials' answer")?;
		*held = Some((id.token.clone(), Timestamp::now() + SignedDuration::from_mins(50)));
		Ok(Zeroizing::new(id.token))
	}
}

impl std::fmt::Debug for Custody {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.debug_struct("Custody")
			.field("url", &self.url)
			.field("identity", &self.identity.as_ref().map(|i| &i.caller))
			.finish_non_exhaustive()
	}
}

/// Who the conductor is to Cloud Run, with no secret of its own: its pod's projected service-account token,
/// exchanged at Google's STS through the workload identity provider, for an ID token of the service account
/// custody's one invoker is.
pub struct Identity {
	/// The projected token's file, which the kubelet renews.
	pub token_file: PathBuf,
	/// `projects/<number>/locations/global/workloadIdentityPools/<pool>/providers/<provider>`.
	pub provider: String,
	/// The service account's email.
	pub caller: String,
	held: tokio::sync::Mutex<Option<(String, Timestamp)>>,
}
impl Identity {
	//@codestyle::skip(swappable-args)
	pub fn new(token_file: PathBuf, provider: String, caller: String) -> Self {
		Self {
			token_file,
			provider,
			caller,
			held: tokio::sync::Mutex::default(),
		}
	}
}

/// Why custody answered no DEK now: nothing the person did, and the call waits.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct NotNow(String);
