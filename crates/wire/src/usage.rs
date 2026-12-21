//! What was spent on vendors, as a service tells the conductor: its feed
//! (`GET /api/conductor/usage?after=&limit=`) is read under a Conductor assertion, from a cursor,
//! like the charge feed.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::prices::Item;

/// `units` of `item`, done at `at`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Used {
	/// Ascending, never reused.
	pub id: i64,
	pub item: Item,
	/// More than 0, in the item's unit.
	pub units: i64,
	pub at: Timestamp,
	/// Whom it was made for, charged as it is taken; none for one charged otherwise (review_archive's
	/// walks, through its charge feed).
	pub user: Option<Uuid>,
	/// Who started what it is part of (a launch): present exactly when `user` is.
	#[serde(default)]
	pub start: Option<crate::prices::Start>,
}

/// A page of a usage feed.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UsagePage {
	/// Ascending by id.
	pub used: Vec<Used>,
	/// The last id of the page; `after` for an empty one.
	pub next: i64,
}
