//! A GBP as the services are told of it: its state on Google, its country (which its reviews'
//! language follows), and the snapshot review_archive is pushed (`PUT /api/conductor/gmbs`).

use std::{collections::BTreeMap, fmt, str::FromStr};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::Invalid;

/// ISO 3166-1 alpha-2, of the countries GBPs are in.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema, strum::VariantArray)]
pub enum Country {
	FR,
	US,
	CA,
	GB,
}

impl Country {
	/// The language its Maps pages, and so its reviews' dates, are read in.
	pub fn lang(self) -> &'static str {
		match self {
			Self::FR => "fr",
			Self::US | Self::CA | Self::GB => "en",
		}
	}

	pub fn as_str(self) -> &'static str {
		match self {
			Self::FR => "FR",
			Self::US => "US",
			Self::CA => "CA",
			Self::GB => "GB",
		}
	}
}

impl FromStr for Country {
	type Err = Invalid;

	fn from_str(raw: &str) -> Result<Self, Invalid> {
		match raw {
			"FR" => Ok(Self::FR),
			"US" => Ok(Self::US),
			"CA" => Ok(Self::CA),
			"GB" => Ok(Self::GB),
			_ => Err(Invalid::new(format!("country {raw:?}: one of FR, US, CA, GB"))),
		}
	}
}

impl fmt::Display for Country {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(self.as_str())
	}
}

/// A GBP's state on Google: every one but a draft's.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum OnGoogle {
	/// Waiting on Google's verification.
	Verifying,
	/// Live: its track is walked.
	Verified,
	/// Suspended by Google.
	Suspended,
}

impl OnGoogle {
	pub fn as_str(self) -> &'static str {
		match self {
			Self::Verifying => "verifying",
			Self::Verified => "verified",
			Self::Suspended => "suspended",
		}
	}
}

impl FromStr for OnGoogle {
	type Err = Invalid;

	fn from_str(raw: &str) -> Result<Self, Invalid> {
		match raw {
			"verifying" => Ok(Self::Verifying),
			"verified" => Ok(Self::Verified),
			"suspended" => Ok(Self::Suspended),
			_ => Err(Invalid::new(format!("state on Google {raw:?}: one of verifying, verified, suspended"))),
		}
	}
}

impl fmt::Display for OnGoogle {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(self.as_str())
	}
}

/// A GBP with a place, as the services are told of it: one on Google without one is not.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Managed {
	/// The conductor's id.
	pub id: i64,
	/// Its gmail's id.
	pub gmail_id: i64,
	/// Its gmail's address.
	pub gmail: String,
	/// The gmail's owner, a concierge `sub`.
	pub owner: Uuid,
	/// The GBP, or its gmail, is removed.
	pub removed: bool,
	/// Its owner's switch; off, the services leave it be.
	pub enabled: bool,
	/// The Google place id.
	pub place_id: String,
	pub state: OnGoogle,
	/// `null` only for a removed GBP from before countries.
	pub country: Option<Country>,
	pub name: String,
	pub address: Option<String>,
}

/// `PUT /api/conductor/gmbs`: every GBP that ever had a place, and what each person's walks may
/// spend, at once.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
	/// Removed ones included.
	pub gmbs: Vec<Managed>,
	/// By `sub`: what their credits, renewed up to the snapshot, and their allocation afford of walks.
	pub allowances: BTreeMap<Uuid, Allowance>,
	/// The last of review_archive's charges these allowances are after.
	pub charges_through: i64,
}

/// What a person's walks may spend.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Allowance {
	/// Walk steps, of any kind.
	Steps(i64),
	/// Every walk step is free.
	Unbounded,
}
