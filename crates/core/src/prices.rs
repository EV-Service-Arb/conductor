//! What an item costs us and what a person is charged for it, both the admin's: an item without a
//! price is refused. Both are for [`Item::per`] units: a model's tokens are priced by the million.
//! What the items are is `sa_wire::prices`.

use std::collections::BTreeMap;

use sa_wire::prices::{ClaudeTokens, Item, OpenAiTokens};
use strum::VariantArray;

/// What a token is worth, in millionths of a dollar: a token buys exactly that much of what we spend.
pub const TOKEN_USD_MICROS: i64 = 1_000;

/// Thousandths over a listing's price ([`sa_wire::prices::ListingAsk`]), for a study on a lattice of its own (a point's, or
/// a city's at a step of its own), so nothing it buys is another study's.
pub const UNSHARED_PREMIUM: i64 = 1200;
const _: () = assert!(UNSHARED_PREMIUM >= 1000, "a study sharing nothing never pays less than one that shares");

/// What each item costs, in tokens ([`Rate::price`]); an item absent is refused.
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

	/// Tokens charged for [`Item::per`] units, rounded up.
	pub fn price(self) -> i64 {
		let d = TOKEN_USD_MICROS * 1000;
		(self.cost * self.multiplier + d - 1).div_euclid(d)
	}

	/// What `units` of `item` cost us, in millionths of a dollar.
	pub fn cost_of(self, item: Item, units: i64) -> i64 {
		(units * self.cost).div_euclid(item.per())
	}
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
	fn a_price_is_its_cost_in_tokens_times_the_multiplier_rounded_up() {
		assert_eq!(Rate::new(17_000, 1_000).price(), 17);
		assert_eq!(Rate::new(17_000, 1_500).price(), 26, "25.5");
		assert_eq!(Rate::new(10_000, 1_100).price(), 11, "no float drift past a whole token");
		assert_eq!(Rate::new(2_830, 1_000).price(), 3);
		assert_eq!(Rate::new(0, 3_000).price(), 0);
	}

	#[test]
	fn every_items_meter_is_one_of_ours() {
		for item in Item::all() {
			crate::meters::of(item);
		}
	}
}
