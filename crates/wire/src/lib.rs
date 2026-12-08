//! What a service and the conductor say to each other, and nothing of how the conductor does its
//! part. No I/O: feature `api` is a service's end of it, in its router.
//!
//! - [`gbp`]: a GBP as the services are told of it, and the snapshot they are pushed;
//! - [`feeds`]: what the conductor's hubs read of a service and push to it, path and page;
//! - [`ids`]: what a source key may name (brands), how its key id looks, and a site key's origin;
//! - [`custody`]: what the conductor asks custody of a person's credential's key;
//! - [`agent`]: how far an agent acts on its own; (feature `api`) an operation that is its own agent tool;
//! - [`dashboards`] (feature `api`): a service's Grafana dashboards, over its document;
//! - [`prices`]: what costs, tool by tool, and what an operation buys or spends;
//! - [`tokens`]: the charge feed a service serves;
//! - [`usage`]: what was spent on vendors, as a service's feed tells it.

pub mod agent;
pub mod custody;
#[cfg(feature = "api")]
pub mod dashboards;
pub mod feeds;
pub mod gbp;
pub mod ids;
pub mod prices;
pub mod tokens;
pub mod usage;

/// Why an input cannot be accepted. The message is what the caller is told, so it names the
/// field and never echoes a secret or PII.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error("{0}")]
pub struct Invalid(pub String);

impl Invalid {
	pub fn new(msg: impl Into<String>) -> Self {
		Self(msg.into())
	}
}

impl From<sa_auth::UnknownKind> for Invalid {
	fn from(e: sa_auth::UnknownKind) -> Self {
		Self(e.to_string())
	}
}
