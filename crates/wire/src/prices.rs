//! What costs: every action a vendor bills us for, and a person pays for. Each tool is an enum of
//! its actions, declared once in the `priced!` below with where it happens and its unit: its variants' `message` is their name, their doc what an admin reads under it.
//! What an item costs and is charged is the conductor's; here is what it is, and what an operation
//! of a service's spends or buys.

use std::{collections::BTreeMap, fmt, marker::PhantomData, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use strum::{EnumMessage, EnumProperty, VariantArray};
use uuid::Uuid;

/// The key the conductor hands a service to buy on, for one call of an operation with a `x-quote`.
pub const KEY_HEADER: &str = "x-sa-places-key";

/// What a service answers such a call with, success or refusal: the [`Units`] it bought on that
/// key, as JSON.
pub const SPENT_HEADER: &str = "x-sa-spent";

/// [`KeyRefused::code`].
pub const KEY_REFUSED: &str = "places_refused";

/// How many of each item: what a service's operation buys at most at the call (`x-quote`), or
/// bought on the key it was handed (`x-sa-spent`).
pub type Units = BTreeMap<Item, i64>;

#[cfg(feature = "api")]
pub use spends::{Buys, Quoted};
#[cfg(feature = "api")]
pub use spends::{Payer, Spends};

/// Whatever model answers.
pub type ModelTokens = (ClaudeTokens, OpenAiTokens);

/// What one operation may buy: a tool's items, or several tools'.
pub trait Tool {
	fn items() -> Vec<Item>;
}

/// What a service answers, 502, when Google refused the key it was handed: Google's own status
/// and body, for the conductor to read as it reads a refusal of its own buy.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KeyRefused {
	/// `places_refused`.
	pub code: String,
	pub error: String,
	pub status: u16,
	pub body: String,
}

/// Where it happens: who counts it and charges for it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, VariantArray, strum::IntoStaticStr, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum Scope {
	/// At the buy, before Google is asked.
	Conductor,
	/// After the fact, through its charge feed.
	ReviewArchive,
	/// sa_browsers' runner: charged as its usage feed is taken, to whom each use names.
	Browsers,
	/// Placement's studies: what a pull bought, charged at its end.
	Placement,
}

/// A Places request on the shared keys, by how Google bills it: both masks ask a display name,
/// which makes them the Pro SKUs.
#[derive(Clone, Copy, Debug, EnumMessage, EnumProperty, Eq, Hash, Ord, PartialEq, PartialOrd, VariantArray, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum PlacesRequest {
	/// Place Details Pro: a place by its id, with its address and point.
	#[strum(message = "Lookup (details)", props(meter = "google:4ED6-464A-2AFC"))]
	Details,
	/// Text Search Pro: places by a name or an address.
	#[strum(message = "Search", props(meter = "google:4FDA-34B1-A910"))]
	Search,
	/// Autocomplete, per request (no session token): suggestions while an address is typed.
	#[strum(message = "Suggestions (as typed)", props(meter = "google:4EF4-B17C-B31A"))]
	Autocomplete,
	/// Geocoding: the town a point on the map lies in, when a review kit's area is drawn.
	#[strum(message = "Town by a point", props(meter = "google:BAC8-4E68-E261"))]
	Geocode,
	/// Place Details Enterprise: a place by its id with its phone, website, hours and photos, a Sync.
	#[strum(message = "Profile (sync)", props(meter = "google:2D9A-3DE0-3766"))]
	Profile,
	/// Place Details Photos: one photo's bytes, a Sync's.
	#[strum(message = "Photo (sync)", props(meter = "google:DCD1-FE97-8C71"))]
	Photo,
}

/// What Street View on the browser's Maps key loads: Google bills each panorama opened (Dynamic
/// Street View), past its free ones a month.
#[derive(Clone, Copy, Debug, EnumMessage, EnumProperty, Eq, Hash, Ord, PartialEq, PartialOrd, VariantArray, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum StreetViewLoad {
	/// The pegman dropped on the map: one panorama opened, walked around in for free.
	#[strum(message = "Panorama", props(meter = "google:658E-F885-E11A"))]
	Panorama,
}

/// What the map in a person's browser loads on the browser's Maps key.
#[derive(Clone, Copy, Debug, EnumMessage, EnumProperty, Eq, Hash, Ord, PartialEq, PartialOrd, VariantArray, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum MapLoad {
	/// A `google.maps.Map` built: one a page session, kept while the page is away.
	#[strum(message = "Map", props(meter = "google:FAF4-3B2D-51B2"))]
	Map,
}

/// A gmail's cloud phone running: Multilogin bills it by the minute.
#[derive(Clone, Copy, Debug, EnumMessage, EnumProperty, Eq, Hash, Ord, PartialEq, PartialOrd, VariantArray, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum PhoneTime {
	/// Each minute a cloud phone runs, from its start to its stop, a started one whole.
	#[strum(message = "Cloud phone")]
	Running,
}

/// A gmail's antidetect browser started: the providers bill a plan, a start is what it is spent on.
#[derive(Clone, Copy, Debug, EnumMessage, EnumProperty, Eq, Hash, Ord, PartialEq, PartialOrd, VariantArray, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum BrowserStart {
	/// GoLogin's Orbita, headless on the runner.
	#[strum(message = "GoLogin")]
	Gologin,
	/// Multilogin's Mimic, through the Multilogin app on the runner.
	#[strum(message = "Multilogin browser")]
	Mimic,
}

/// Google's places for a term about an area, in its order, read to a depth: a study's pull's or a scan's,
/// of the Via its run names (gmaps_scan_listing), in that Via's units.
#[derive(Clone, Copy, Debug, EnumMessage, EnumProperty, Eq, Hash, Ord, PartialEq, PartialOrd, VariantArray, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum ListingAsk {
	/// Google Places Text Search, each place described (Enterprise), a page of 20 a request.
	#[strum(message = "Google Places", props(meter = "google:E967-44BC-B44D", unit = "request"))]
	Places,
	/// Google Places Text Search, ids only (Essentials IDs Only), a page of 20 a request: Google bills it
	/// nothing, so no meter counts it; the daily quota still does.
	#[strum(message = "Google Places, ids only", props(unit = "request"))]
	PlacesIds,
	/// DataForSEO's live Maps SERP, up to 100 places a task, each described whatever is asked.
	#[strum(message = "DataForSEO", props(unit = "task"))]
	DataForSeo,
}

/// A place described — its name, point, rating and reviews, what a rival's card reads — of the Via its
/// run names (gmaps_scan_listing).
#[derive(Clone, Copy, Debug, EnumMessage, EnumProperty, Eq, Hash, Ord, PartialEq, PartialOrd, VariantArray, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum PlaceAsk {
	/// Google Places Place Details Enterprise, a request.
	#[strum(message = "Google Places", props(meter = "google:2D9A-3DE0-3766", unit = "request"))]
	Places,
	/// DataForSEO's live Business Profile, a task.
	#[strum(message = "DataForSEO", props(unit = "task"))]
	DataForSeo,
}

/// What a study asks the Google Ads API for: free per request, within the developer token's
/// daily quota.
#[derive(Clone, Copy, Debug, EnumMessage, EnumProperty, Eq, Hash, Ord, PartialEq, PartialOrd, VariantArray, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum AdsRequest {
	/// `geoTargetConstants:suggest`: the Ads location a study's place is.
	#[strum(message = "Location")]
	Location,
	/// `generateKeywordIdeas`: a keyword group's monthly search volumes there.
	#[strum(message = "Search volumes")]
	KeywordIdeas,
	/// `generateKeywordHistoricalMetrics`: a category's keywords' volumes, which weigh its terms.
	#[strum(message = "Keyword volumes")]
	HistoricalMetrics,
}

/// The Maps pack, whoever this conductor attached to answer it (gmaps_scan_pack).
#[derive(Clone, Copy, Debug, EnumMessage, EnumProperty, Eq, Hash, Ord, PartialEq, PartialOrd, VariantArray, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum MapsAsk {
	/// The Maps pack at a rank scan's point, to its depth.
	#[strum(message = "Maps pack (scan)")]
	Pack,
}

/// An AI engine's answer to a rank scan's term, whoever this conductor attached to answer it (gmaps_scan_ai).
#[derive(Clone, Copy, Debug, EnumMessage, EnumProperty, Eq, Hash, Ord, PartialEq, PartialOrd, VariantArray, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum AnswersAsk {
	/// ChatGPT's answer to a term, asked of a country.
	#[strum(message = "ChatGPT answer (scan)")]
	ChatGpt,
	/// Gemini's answer to a term, asked from a point.
	#[strum(message = "Gemini answer (scan)")]
	Gemini,
	/// Perplexity's answer to a term, asked of a country; priced at the most its answer's tokens bill.
	#[strum(message = "Perplexity answer (scan)")]
	Perplexity,
	/// Google's AI Mode answer to a term, asked from a point.
	#[strum(message = "AI Mode answer (scan)")]
	AiMode,
	/// The AI Overview over Google's results for a term, asked from a point; one not shown is still billed.
	#[strum(message = "AI Overview (scan)")]
	AiOverview,
}

/// Keyword data, whoever this conductor attached to answer it (gmaps_scan_keywords).
#[derive(Clone, Copy, Debug, EnumMessage, EnumProperty, Eq, Hash, Ord, PartialEq, PartialOrd, VariantArray, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum KeywordsAsk {
	/// Keywords Google Ads relates to some, with their volumes.
	#[strum(message = "Keyword ideas")]
	Ideas,
	/// Keywords' monthly volumes.
	#[strum(message = "Keyword volumes")]
	Volumes,
}

macro_rules! model_tokens {
	($($(#[$doc:meta])+ $ty:ident;)+) => {
		$($(#[$doc])+
		#[derive(Clone, Copy, Debug, EnumMessage, EnumProperty, Eq, Hash, Ord, PartialEq, PartialOrd, VariantArray, strum::IntoStaticStr)]
		#[strum(serialize_all = "snake_case")]
		pub enum $ty {
			/// The prompt's tokens not read from its cache.
			#[strum(message = "Input")]
			Input,
			/// The prompt's tokens written to its cache.
			#[strum(message = "Cache write")]
			CacheWrite,
			/// The prompt's tokens read from its cache.
			#[strum(message = "Cache read")]
			CacheRead,
			/// What the model wrote, its thinking with it.
			#[strum(message = "Output")]
			Output,
		})+
	};
}

model_tokens! {
	/// What Claude reads and writes, by how Anthropic bills it.
	ClaudeTokens;
	/// What OpenAI's model reads and writes, by how OpenAI bills it.
	// shortcut: a prompt past 272k tokens lists at twice these, to be its own items once a prompt gets there
	OpenAiTokens;
}

/// What a walk down a place's reviews does in its browser, each time it does it.
#[derive(Clone, Copy, Debug, EnumMessage, EnumProperty, Eq, Hash, Ord, PartialEq, PartialOrd, VariantArray, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum WalkStep {
	/// Opening the place's page, and answering the consent page.
	#[strum(message = "Open the place")]
	Open,
	/// The Reviews tab, and its histogram.
	#[strum(message = "Reviews tab")]
	Reviews,
	/// The sort menu and "Newest".
	#[strum(message = "Sort by newest")]
	Sort,
	/// Each click on the sort button past the first.
	#[strum(message = "Sort, again")]
	SortRetry,
	/// One scroll of the feed, and the screen of cards it loads.
	#[strum(message = "Scroll")]
	Step,
}

macro_rules! priced {
	($($tool:ident($ty:ident) = $key:literal, $scope:ident, $per:literal $unit:literal, $title:literal;)+) => {
		/// One costly action: `<tool>.<variant>` on the wire.
		#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
		pub enum Item {
			$($tool($ty),)+
		}

		impl Item {
			/// Every costly action, tool by tool, each in its declaration order.
			pub fn all() -> impl Iterator<Item = Self> {
				std::iter::empty()$(.chain($ty::VARIANTS.iter().map(|v| Self::$tool(*v))))+
			}

			pub fn scope(self) -> Scope {
				match self {
					$(Self::$tool(_) => Scope::$scope,)+
				}
			}

			/// What one is counted in: its tool's, or its variant's own where its units are another's.
			pub fn unit(self) -> &'static str {
				match self {
					$(Self::$tool(v) => v.get_str("unit").unwrap_or($unit),)+
				}
			}

			/// How many units its price and cost are for.
			pub fn per(self) -> i64 {
				match self {
					$(Self::$tool(_) => $per,)+
				}
			}

			/// The tool's key, the part before the dot.
			pub fn tool(self) -> &'static str {
				match self {
					$(Self::$tool(_) => $key,)+
				}
			}

			/// What the tool is, as an admin reads it.
			pub fn tool_title(self) -> &'static str {
				match self {
					$(Self::$tool(_) => $title,)+
				}
			}

			/// The key of the vendor's meter it draws on, if it has one: `<vendor>:<sku>`.
			pub fn meter_key(self) -> Option<&'static str> {
				match self {
					$(Self::$tool(v) => v.get_str("meter"),)+
				}
			}

			fn variant(self) -> (&'static str, Option<&'static str>, Option<&'static str>) {
				match self {
					$(Self::$tool(v) => (v.into(), v.get_message(), v.get_documentation()),)+
				}
			}
		}

		$(impl From<$ty> for Item {
			fn from(v: $ty) -> Self {
				Self::$tool(v)
			}
		}

		impl Tool for $ty {
			fn items() -> Vec<Item> {
				$ty::VARIANTS.iter().map(|v| Item::$tool(*v)).collect()
			}
		})+
	};
}

priced! {
	Places(PlacesRequest) = "places", Conductor, 1 "request", "Google Places on the shared keys";
	StreetView(StreetViewLoad) = "street_view", Conductor, 1 "panorama", "Google Street View on the map";
	Map(MapLoad) = "map", Conductor, 1 "load", "Google Maps in the browser";
	Walk(WalkStep) = "walk", ReviewArchive, 1 "step", "A walk down a place's reviews";
	Phone(PhoneTime) = "phone", Browsers, 1 "minute", "Multilogin's cloud phones";
	Listing(ListingAsk) = "listing", Placement, 1 "unit", "A listing of Google's (a study's pull, a scan)";
	Place(PlaceAsk) = "place", Placement, 1 "unit", "A place described (a scan's rival)";
	Ads(AdsRequest) = "ads", Placement, 1 "request", "Google Ads API";
	Maps(MapsAsk) = "maps", Placement, 1 "pack", "The Maps pack";
	Keywords(KeywordsAsk) = "keywords", Placement, 1 "ask", "Keyword data";
	Answers(AnswersAsk) = "answers", Placement, 1 "answer", "AI answers";
	Browser(BrowserStart) = "browser", Browsers, 1 "start", "Antidetect browsers";
	Claude(ClaudeTokens) = "claude", Conductor, 1_000_000 "token", "Claude Opus 5.5, the assistant's model";
	OpenAi(OpenAiTokens) = "openai", Conductor, 1_000_000 "token", "OpenAI GPT-5.6 Terra, the assistant's model";
}

impl<A: Tool, B: Tool> Tool for (A, B) {
	fn items() -> Vec<Item> {
		[A::items(), B::items()].concat()
	}
}

// r[impl wallet.automated]
/// Who started what spends (docs/spec/wallet.md): only a person's own action reaches past what they allocated.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Start {
	Person,
	Automation,
}

/// Whose money a spend draws on, and how far it may reach.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Wallet {
	pub user: Uuid,
	pub start: Start,
}

/// Who buys of `T`'s items are made for (`W`, as their service names a person), charged for them. What spends takes one, so a handler gets it from its `Spends` and its operation says what
/// it spends.
pub struct Spender<T, W = Uuid> {
	who: W,
	tool: PhantomData<fn() -> T>,
}

impl<T, W: Copy> Spender<T, W> {
	pub fn new(who: W) -> Self {
		Self { who, tool: PhantomData }
	}

	pub fn user(&self) -> W {
		self.who
	}
}

impl<T, W: Copy> Clone for Spender<T, W> {
	fn clone(&self) -> Self {
		*self
	}
}
impl<T, W: Copy> Copy for Spender<T, W> {}

#[cfg(feature = "api")]
mod spends {
	use std::marker::PhantomData;

	use axum::{extract::FromRequestParts, http::request::Parts};
	use ev_lib::api::{
		GenContext, OperationInput,
		openapi::{Operation, Response, StatusCode},
	};

	use super::{Item, KEY_HEADER, Spender, Tool};

	/// A service's caller, as whom they pay.
	pub trait Payer {
		type Who: Copy;
		fn payer(&self) -> Self::Who;
	}

	impl Payer for sa_auth::User {
		type Who = uuid::Uuid;

		fn payer(&self) -> uuid::Uuid {
			self.sub.parse().expect("the conductor asserts a concierge user id")
		}
	}

	/// A handler's caller `E`, and the [`Spender`] its buys of `T`'s items are made for: the
	/// operation's `x-spends` is those items.
	pub struct Spends<T, E: Payer>(pub E, pub Spender<T, E::Who>);

	impl<S: Send + Sync, T, E: FromRequestParts<S> + Payer + Send> FromRequestParts<S> for Spends<T, E> {
		type Rejection = E::Rejection;

		async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
			let caller = E::from_request_parts(parts, state).await?;
			let by = Spender::new(caller.payer());
			Ok(Self(caller, by))
		}
	}

	impl<T: Tool, E: OperationInput + Payer> OperationInput for Spends<T, E> {
		fn operation_input(ctx: &mut GenContext, op: &mut Operation) {
			E::operation_input(ctx, op);
			let items = T::items().iter().map(|i| serde_json::Value::String(i.to_string())).collect();
			assert!(op.extensions.insert("x-spends".into(), serde_json::Value::Array(items)).is_none(), "one Spends a handler");
		}

		fn inferred_early_responses(ctx: &mut GenContext, op: &mut Operation) -> Vec<(Option<StatusCode>, Response)> {
			E::inferred_early_responses(ctx, op)
		}
	}

	/// What an operation buys at the call, at most: the conductor quotes it before the call, and
	/// hands the key to buy on.
	pub trait Quoted {
		fn quote() -> Vec<(Item, i64)>;
	}

	/// The key the conductor handed this call ([`KEY_HEADER`]); none, it hands none. The
	/// operation's `x-spends` is `T`'s items, its `x-quote` how many of each at most.
	pub struct Buys<T>(Option<String>, PhantomData<fn() -> T>);

	impl<T> Buys<T> {
		/// The key handed; none, the conductor handed none.
		pub fn key(&self) -> Option<&str> {
			self.0.as_deref()
		}
	}

	impl<S: Send + Sync, T> FromRequestParts<S> for Buys<T> {
		type Rejection = std::convert::Infallible;

		async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
			let key = parts
				.headers
				.get(KEY_HEADER)
				.map(|k| k.to_str().expect("the conductor hands a key as Google issues it: ASCII").to_owned());
			Ok(Self(key, PhantomData))
		}
	}

	impl<T: Quoted> OperationInput for Buys<T> {
		fn operation_input(_: &mut GenContext, op: &mut Operation) {
			let quote = T::quote();
			assert!(quote.iter().all(|(_, n)| *n > 0), "a quote is of 1 or more of each item");
			let items = quote.iter().map(|(i, _)| serde_json::Value::String(i.to_string())).collect();
			assert!(op.extensions.insert("x-spends".into(), serde_json::Value::Array(items)).is_none(), "one Spends a handler");
			let quote = quote.into_iter().map(|(i, n)| (i.to_string(), serde_json::Value::from(n))).collect();
			op.extensions.insert("x-quote".into(), serde_json::Value::Object(quote));
		}
	}
}

impl Item {
	/// Its name, as an admin reads it.
	pub fn title(self) -> &'static str {
		self.variant().1.expect("every priced variant has a message")
	}

	/// What it is that costs, as an admin reads it.
	pub fn description(self) -> &'static str {
		self.variant().2.expect("every priced variant has a doc")
	}
}

impl schemars::JsonSchema for Item {
	fn schema_name() -> std::borrow::Cow<'static, str> {
		"PricedItem".into()
	}

	fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
		schemars::json_schema!({ "type": "string", "enum": Self::all().map(|i| i.to_string()).collect::<Vec<_>>() })
	}
}

impl fmt::Display for Item {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "{}.{}", self.tool(), self.variant().0)
	}
}

/// Not one of [`Item::all`].
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error("{0:?} is nothing priced")]
pub struct UnknownItem(pub String);

impl FromStr for Item {
	type Err = UnknownItem;

	fn from_str(s: &str) -> Result<Self, Self::Err> {
		Self::all().find(|i| i.to_string() == s).ok_or_else(|| UnknownItem(s.to_owned()))
	}
}

impl Serialize for Item {
	fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
		s.collect_str(self)
	}
}

impl<'de> Deserialize<'de> for Item {
	fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
		String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn every_item_is_named_described_and_round_trips() {
		for item in Item::all() {
			assert!(!item.title().is_empty(), "{item}");
			assert!(!item.description().is_empty(), "{item}");
			assert_eq!(item.to_string().parse::<Item>(), Ok(item));
		}
	}
}
