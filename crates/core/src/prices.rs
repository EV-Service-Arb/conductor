//! What an item costs us and what a person is charged for it, both the admin's: an item without a
//! price is refused. Both are for [`Item::per`] units: a model's tokens are priced by the million.
//! What the items are is `sa_wire::prices`.

use std::collections::BTreeMap;

use sa_wire::prices::{ClaudeTokens, Item, OpenAiTokens};
use strum::VariantArray;

/// Thousandths over a listing's price ([`sa_wire::prices::ListingAsk`]), for a study on a lattice of its own (a point's, or
/// a city's at a step of its own), so nothing it buys is another study's.
pub const UNSHARED_PREMIUM: i64 = 1200;
const _: () = assert!(UNSHARED_PREMIUM >= 1000, "a study sharing nothing never pays less than one that shares");

/// What each item costs, in millionths of a dollar ([`Rate::price`]); an item absent is refused.
pub type Prices = BTreeMap<Item, i64>;

/// An item's terms, both the admin's: what [`Item::per`] units cost us and the premium charged over it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rate {
	/// Millionths of a dollar.
	pub cost: i64,
	/// Thousandths: 1000 charges at cost.
	pub multiplier: i64,
}

impl Rate {
	//@codestyle::skip(swappable-args)
	pub fn new(cost: i64, multiplier: i64) -> Self {
		assert!(cost >= 0, "a cost and a multiplier are 0 or more: {cost}, {multiplier}");
		assert!(multiplier >= 0, "a cost and a multiplier are 0 or more: {cost}, {multiplier}");
		Self { cost, multiplier }
	}

	/// Millionths of a dollar charged for [`Item::per`] units, rounded up.
	pub fn price(self) -> i64 {
		(self.cost * self.multiplier + 999).div_euclid(1000)
	}

	/// Millionths of a dollar charged for `units` of `item`, rounded up.
	pub fn charged(self, item: Item, units: i64) -> i64 {
		(units * self.price() + item.per() - 1).div_euclid(item.per())
	}

	/// What `units` of `item` cost us, in millionths of a dollar.
	pub fn cost_of(self, item: Item, units: i64) -> i64 {
		(units * self.cost).div_euclid(item.per())
	}
}

/// Millionths of a dollar, as a person reads them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Usd(pub i64);

impl std::fmt::Display for Usd {
	/// Cents, and under a dollar the rest of a sub-cent amount: `$12.30` (of 12.304), `$0.0017`.
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		let (sign, n) = if self.0 < 0 { ("-", -self.0) } else { ("", self.0) };
		let (whole, frac) = (n.div_euclid(1_000_000), n.rem_euclid(1_000_000));
		let digits = format!("{frac:06}");
		let shown = match digits.trim_end_matches('0').len() {
			_ if whole > 0 => &digits[..2], // `$9.264` reads as nine thousand
			..=2 => &digits[..2],
			n => &digits[..n],
		};
		write!(f, "{sign}${whole}.{shown}")
	}
}

/// A spend refused past what its person reaches (docs/spec/wallet.md).
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error("{why}")]
pub struct Unpaid {
	/// What the person is told.
	pub why: String,
	/// Money moved to their SA account is what it lacks; else credits, a mandate, its caps, or banking's answer.
	pub sa_balance: bool,
}

/// Who an answer is asked of, each for the one model its tool is priced as: nothing unpriced is asked.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, VariantArray, strum::Display)]
pub enum Provider {
	Claude,
	#[strum(to_string = "OpenAI")]
	OpenAi,
}

impl Provider {
	/// What an answer of its read and wrote: input, cache write, cache read, output.
	pub fn used(self, [input, cache_write, cache_read, output]: [i64; 4]) -> [(Item, i64); 4] {
		match self {
			Self::Claude => [
				(ClaudeTokens::Input.into(), input),
				(ClaudeTokens::CacheWrite.into(), cache_write),
				(ClaudeTokens::CacheRead.into(), cache_read),
				(ClaudeTokens::Output.into(), output),
			],
			Self::OpenAi => [
				(OpenAiTokens::Input.into(), input),
				(OpenAiTokens::CacheWrite.into(), cache_write),
				(OpenAiTokens::CacheRead.into(), cache_read),
				(OpenAiTokens::Output.into(), output),
			],
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_price_is_its_cost_times_the_multiplier_rounded_up() {
		assert_eq!(Rate::new(17_000, 1_000).price(), 17_000);
		assert_eq!(Rate::new(17_001, 1_500).price(), 25_502, "25 501.5");
		assert_eq!(Rate::new(10_000, 1_100).price(), 11_000, "no float drift");
		assert_eq!(Rate::new(0, 3_000).price(), 0);
	}

	#[test]
	fn dollars_read_to_the_cent_and_below_one_only_as_far_as_they_go() {
		assert_eq!(Usd(12_300_000).to_string(), "$12.30");
		assert_eq!(Usd(1_700).to_string(), "$0.0017");
		assert_eq!(Usd(0).to_string(), "$0.00");
		assert_eq!(Usd(-20_000).to_string(), "-$0.02");
	}

	#[test]
	fn every_items_meter_is_one_of_ours() {
		for item in Item::all() {
			crate::meters::of(item);
		}
	}
}
