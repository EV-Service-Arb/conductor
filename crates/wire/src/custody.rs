//! What the conductor and custody say to each other. Custody holds the key a person's model credentials are
//! wrapped under; it wraps and unwraps a credential's own key (a DEK), never the credential, and only for the
//! conductor's workload.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Whose credential with which provider: what a DEK is bound to, so one wrapped for one person never unwraps
/// under another's name.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Of {
	pub user: Uuid,
	pub credential: Credential,
}
impl Of {
	/// What the wrap is bound to.
	pub fn aad(&self) -> Vec<u8> {
		[b"sa-custody/v1/".as_slice(), self.user.as_bytes(), b"/", self.credential.as_ref().as_bytes()].concat()
	}
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, strum::AsRefStr, strum::Display)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum Credential {
	Claude,
	OpenAi,
}

/// Why a DEK is unwrapped.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize, strum::AsRefStr, strum::Display)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum Purpose {
	/// A request of the person's own session: the assistant, a reply written, their MCP client.
	Answer,
	/// The mail of a gmail they own, read and answered in the background.
	Mail,
}

/// `POST /wrap`: a fresh DEK, base64. No `Debug`: it holds the DEK.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Wrap {
	pub of: Of,
	pub dek: String,
}

/// `POST /unwrap`.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Unwrap {
	pub of: Of,
	pub purpose: Purpose,
	/// Logged on both sides: which of the conductor's calls asked.
	pub request: Uuid,
	/// What `/wrap` answered, base64.
	pub wrapped: String,
}

/// `/wrap`'s answer: the DEK wrapped, base64.
#[derive(Debug, Deserialize, Serialize)]
pub struct Wrapped {
	pub wrapped: String,
}

/// `/unwrap`'s answer: the DEK, base64.
#[derive(Deserialize, Serialize)]
pub struct Dek {
	pub dek: String,
}
