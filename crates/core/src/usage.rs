//! Whose bill a use lands on, and a Google answer bought as the queries cache is told it. What a
//! service tells of its own uses is `sa_wire::usage`.

use sa_wire::prices::Item;
use serde::{Deserialize, Serialize};

/// Whose bill it lands on.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, strum::EnumString, strum::IntoStaticStr, schemars::JsonSchema, strum::VariantArray)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum Bill {
	/// Our keys, accounts and machines.
	Ours,
	/// A person's own key.
	Theirs,
}

/// One Google answer bought, as the queries cache is told it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Billed {
	pub item: Item,
	pub bill: Bill,
	/// The Google billing account whose key paid: one of the conductor's on our bill, none on theirs.
	pub account: Option<String>,
	/// Of its item's: a listing read over several pages is several requests.
	pub units: i64,
}
