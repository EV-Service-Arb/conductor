//! The charge feed a service serves (`GET /api/conductor/charges`): what each walk did, for the
//! conductor to price and charge.

use std::collections::BTreeMap;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// What a walk did, for the conductor to charge at its prices.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Charge {
	/// Ascending, never reused.
	pub id: i64,
	/// `run:<run id>`.
	pub key: String,
	/// Who pays, by `sub`; never empty.
	pub payers: Vec<Uuid>,
	/// What the run did, in each item's units.
	pub used: BTreeMap<crate::prices::Item, i64>,
	/// The run failed or met a failure: what each paid is owed back.
	pub kick_back: bool,
	/// The place, as the ledger names it.
	pub label: String,
	/// When the run ended.
	pub at: Timestamp,
}

/// A page of the charge feed.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChargePage {
	/// Ascending by id.
	pub charges: Vec<Charge>,
	/// The last id of the page; `after` for an empty one.
	pub next: i64,
}
