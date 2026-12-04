//! A GBP's life as the conductor keeps it: the states it moves through, its gmail's role on it,
//! its phone's spelling. What the services are told of one is `sa_wire::gbp`.

use std::{fmt, str::FromStr};

use sa_wire::{Invalid, gbp::OnGoogle};
use serde::{Deserialize, Serialize};

/// A phone as a GBP holds it, one live GBP's: an optional `+`, then digits, from what a person
/// types (digits, spaces, `+-().`).
pub fn phone(raw: &str) -> Result<String, Invalid> {
	let typed = raw.trim();
	let refused = || Invalid::new(format!("{raw:?} is not a phone number"));
	if typed.is_empty() || !typed.chars().all(|c| c.is_ascii_digit() || "+-(). ".contains(c)) {
		return Err(refused());
	}
	let canonical: String = typed.chars().filter(|c| c.is_ascii_digit() || *c == '+').collect();
	let digits = canonical.strip_prefix('+').unwrap_or(&canonical);
	match !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
		true => Ok(canonical),
		false => Err(refused()),
	}
}

/// What a GBP's gmail is on it: created on or transferred to it, or managing it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "GbpRole")]
pub enum Role {
	Owner,
	Manager,
}

impl Role {
	pub fn as_str(self) -> &'static str {
		match self {
			Self::Owner => "owner",
			Self::Manager => "manager",
		}
	}
}

impl FromStr for Role {
	type Err = Invalid;

	fn from_str(raw: &str) -> Result<Self, Invalid> {
		match raw {
			"owner" => Ok(Self::Owner),
			"manager" => Ok(Self::Manager),
			_ => Err(Invalid::new(format!("role {raw:?}: owner or manager"))),
		}
	}
}

/// ```text
/// Draft ─▶ Verifying ─▶ Verified ⇄ Suspended
///             ▲ └──────────┘          │
///             └───────────────────────┘
/// ```
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum State {
	/// Not on Google yet: no place.
	Draft,
	/// On Google, Google verifying it: not on Maps, so its place may be unknown.
	Verifying,
	/// On Maps: its place is certain.
	Verified,
	/// Off Maps: its place, if it had none, may still be unknown.
	Suspended,
}

impl State {
	/// Where a GBP in `self` may move.
	pub fn nexts(self) -> &'static [Self] {
		match self {
			Self::Draft => &[Self::Verifying],
			Self::Verifying => &[Self::Verified],
			Self::Verified => &[Self::Suspended, Self::Verifying],
			Self::Suspended => &[Self::Verified, Self::Verifying],
		}
	}

	/// `to`, if [`Self::nexts`] has it.
	pub fn next(self, to: Self) -> Result<Self, Invalid> {
		match self.nexts().contains(&to) {
			true => Ok(to),
			false => Err(Invalid::new(format!("a {self} GBP cannot become {to}"))),
		}
	}

	pub fn as_str(self) -> &'static str {
		match self {
			Self::Draft => "draft",
			Self::Verifying => "verifying",
			Self::Verified => "verified",
			Self::Suspended => "suspended",
		}
	}
}

impl FromStr for State {
	type Err = Invalid;

	fn from_str(raw: &str) -> Result<Self, Invalid> {
		match raw {
			"draft" => Ok(Self::Draft),
			"verifying" => Ok(Self::Verifying),
			"verified" => Ok(Self::Verified),
			"suspended" => Ok(Self::Suspended),
			_ => Err(Invalid::new(format!("state {raw:?}: one of draft, verifying, verified, suspended"))),
		}
	}
}

impl fmt::Display for State {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(self.as_str())
	}
}

impl From<OnGoogle> for State {
	fn from(s: OnGoogle) -> Self {
		match s {
			OnGoogle::Verifying => Self::Verifying,
			OnGoogle::Verified => Self::Verified,
			OnGoogle::Suspended => Self::Suspended,
		}
	}
}

impl TryFrom<State> for OnGoogle {
	type Error = Invalid;

	fn try_from(s: State) -> Result<Self, Invalid> {
		match s {
			State::Draft => Err(Invalid::new("a GBP on Google is verifying, verified or suspended; a draft is created by its name".to_owned())),
			State::Verifying => Ok(Self::Verifying),
			State::Verified => Ok(Self::Verified),
			State::Suspended => Ok(Self::Suspended),
		}
	}
}
