//! The queries cache: what was paid for a query, kept by the conductor, so nobody pays for the
//! same query twice (docs/ARCHITECTURE.md, Queries cache). Never over HTTP.

use std::{fmt, str::FromStr};

use jiff::Timestamp;
use sa_wire::Invalid;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// How long a claim holds a key while its holder buys.
pub const LEASE: jiff::SignedDuration = jiff::SignedDuration::from_secs(30);

/// Whose digest a key is: each client derives its own from its requests.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
	/// `sa_places`: the conductor's Places requests.
	Places,
	/// Placement's requests, [`gop`]'s digest: a study's Places searches, bought by the conductor
	/// for a pull. Never over HTTP.
	Gop,
}

impl Scheme {
	pub const ALL: [Self; 2] = [Self::Places, Self::Gop];

	pub fn as_str(self) -> &'static str {
		match self {
			Self::Places => "places",
			Self::Gop => "gop",
		}
	}
}

impl FromStr for Scheme {
	type Err = Invalid;

	fn from_str(s: &str) -> Result<Self, Invalid> {
		Self::ALL
			.into_iter()
			.find(|k| k.as_str() == s)
			.ok_or_else(|| Invalid::new(format!("no queries cache scheme {s:?}")))
	}
}

impl fmt::Display for Scheme {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(self.as_str())
	}
}

/// A request's SHA-256, 64 hex characters on the wire.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Key(pub [u8; 32]);

impl Key {
	pub fn of(request: &str) -> Self {
		Self(Sha256::digest(request).into())
	}
}

impl FromStr for Key {
	type Err = Invalid;

	fn from_str(s: &str) -> Result<Self, Invalid> {
		let bytes = hex::decode(s).map_err(|_| Invalid::new("a query's key is 64 hex characters"))?;
		Ok(Self(bytes.try_into().map_err(|_| Invalid::new("a query's key is 64 hex characters"))?))
	}
}

impl fmt::Display for Key {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(&hex::encode(self.0))
	}
}

impl Serialize for Key {
	fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
		s.collect_str(self)
	}
}

impl<'de> Deserialize<'de> for Key {
	fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
		String::deserialize(d)?.parse().map_err(|e: Invalid| serde::de::Error::custom(e.0))
	}
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Stored {
	pub answer: serde_json::Value,
	pub fetched_at: Timestamp,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Claim {
	Stored(Stored),
	/// The caller buys it, then PUTs it.
	Granted {
		until: Timestamp,
	},
	/// Another caller is buying it: ask again.
	Held {
		until: Timestamp,
	},
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Put {
	pub answer: serde_json::Value,
	/// What was asked, headers aside: method, URL, field mask and body.
	pub request: String,
	/// What it was bought as; `None`, kept from another answer bought, nothing billed for it.
	pub bought: Option<crate::usage::Billed>,
}

/// One version of an answer, a line of `panel queries-cache export` and `import`: what moves
/// between two conductors' databases.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Version {
	pub scheme: Scheme,
	pub key: Key,
	pub request: String,
	pub answer: serde_json::Value,
	pub fetched_at: Timestamp,
}

/// What a [`Scheme::Gop`] key is the digest of: the request's URL, as Google serves it, and its body.
pub fn gop(url: &str, body: &str) -> String {
	format!("{url}\n{body}")
}
