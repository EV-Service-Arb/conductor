//! Placement's studies (docs/ARCHITECTURE.md, Placement): the conductor builds a study's
//! [`Definition`] from one of its areas and a category version, and placement's library builds it,
//! in process, out of the work dir and this conductor's queries cache. A published study is a
//! definition kept frozen, built the same way.
//!
//! ```text
//! GET  /placement/catalog                   → the countries placement holds a base for
//! GET  /placement/study?area&version        → Definition → its payload, built once and kept
//! GET  /placement/study/quote?area&version&depth&precision
//!                                           → what a pull at that reach buys, in listings and in each Via's
//!                                             units, at what a unit costs
//! POST /placement/study/pull?area&version&depth&precision&via
//!                                           → held: what the study lacks at the reach, each listing bought of
//!                                             the Via, asked again until it lacks none or the budget runs out
//!                                             past the first round (short) → built again, charged what was bought
//! POST /placement/tiers?area&trade&country  settings (Apply's body) → how they file what the area holds,
//!                                           what a whole pull lacks; nothing bought or kept
//! GET  /placement/studies/{sha}             a published one, as the study above
//! GET  /placement/studies/{sha}/quote?depth&precision
//! POST /placement/studies/{sha}/pull?depth&precision&via  as the pull above, charged to whoever pulls
//! POST /library/studies                     publish: on a released version, or releasing it
//! GET  /library/studies?trade&country&area
//! POST /library/studies/{sha}/withdraw
//! ```

use std::{
	collections::HashMap,
	path::PathBuf,
	sync::{Arc, Mutex},
	time::SystemTime,
};

use axum::{
	Extension, Json,
	body::Bytes,
	extract::State,
	http::{Method, header},
	response::{IntoResponse, NoContent, Response},
};
use ev_lib::api::{
	Body, Created, GenContext, Ids, JsonSchema, OperationOutput, Params, Refusal,
	openapi::{MediaType, Operation, Response as Answer, SchemaObject, StatusCode as Status},
};
use gmaps_scan::{Answered, Evidence, Held, Work};
use gmaps_scan_core::{Area, Country, Cover, Definition, Key as AskKey, LatLng, Node, Reach, Sampling, Searches, Via, grid::Bbox, postal::Postal};
use gmaps_scan_listing::Listings;
use jiff::Timestamp;
use sa_auth::Study;
use sa_core::queries_cache::{Key, Scheme};
use sa_panel::{
	Panel,
	areas::Mode,
	bought::{BuyError, Purse},
	categories::{Body as Settings, Key as CategoryKey},
	library::{NewListing, Release},
	placement::End,
	store::Store,
};
use sa_wire::{
	gbp,
	prices::{ListingAsk, Payer, PlacesRequest, Spender, Spends, Wallet},
};
use serde::{Deserialize, Serialize};
use strum::VariantArray;

use crate::{
	api::{ApiResult, Code},
	categories::SettingsIn,
	http::{ApiRoute, ApiState, Flags, Gate, SLOW, USER},
	library::PublishedStudyDto,
	signin::{Caller, Freshness},
};

/// A pull spends: not on a permission revoked a minute ago.
const PULL: Gate = sa_auth::Gate::USER.with(Flags {
	freshness: Freshness::Fresh,
	slow: true,
	upstream: false,
});

type Slot = Arc<tokio::sync::Mutex<Option<Bytes>>>;

/// Placement's work dir, every payload built over it, who may answer a listing or a place, and what answers
/// the Maps pack, keyword data and AI answers: none, they are not offered here.
#[derive(Clone)]
pub struct Placement {
	dir: PathBuf,
	pub(crate) listings: Arc<Listings>,
	pub(crate) packs: Option<Arc<gmaps_scan_pack::Packs>>,
	pub(crate) keywords: Option<Arc<gmaps_scan_keywords::Keywords>>,
	pub(crate) answers: Option<Arc<gmaps_scan_ai::Answers>>,
	// shortcut: unbounded, one payload per area × category any operator opened; an LRU when the process grows
	built: Arc<Mutex<HashMap<String, Slot>>>,
}
impl Placement {
	/// Over the work dir at `dir` (`PANEL_PLACEMENT_DIR`).
	pub fn new(
		dir: PathBuf,
		listings: Listings,
		packs: Option<gmaps_scan_pack::Packs>,
		keywords: Option<gmaps_scan_keywords::Keywords>,
		answers: Option<gmaps_scan_ai::Answers>,
	) -> Self {
		Self {
			dir,
			listings: Arc::new(listings),
			packs: packs.map(Arc::new),
			keywords: keywords.map(Arc::new),
			answers: answers.map(Arc::new),
			built: Arc::default(),
		}
	}

	/// Every answer held, the history's included, in the context of `areas`: what placement's fit reads.
	pub async fn harvest(&self, store: Store, areas: Vec<sa_panel::areas::Area>) -> eyre::Result<Vec<Evidence>> {
		let areas: Vec<Area> = areas
			.into_iter()
			.filter_map(|a| {
				let country = a.country.parse().ok()?; // placement holds no base there, so nothing was studied
				Some(placed(a, country))
			})
			.collect();
		let held = Cached {
			store,
			rt: tokio::runtime::Handle::current(),
		};
		let dir = self.dir.clone();
		tokio::task::spawn_blocking(move || gmaps_scan::harvest(&areas, &Work::at(dir, Box::new(held))))
			.await
			.unwrap_or_else(|e| std::panic::resume_unwind(e.into_panic()))
	}

	/// One study's: a pull and a read of it take turns.
	fn slot(&self, sha: &str) -> Slot {
		self.built.lock().expect("no holder panics").entry(sha.to_owned()).or_default().clone()
	}
}

/// The answers this conductor's queries cache keeps, read from the blocking thread a build runs on.
struct Cached {
	store: Store,
	rt: tokio::runtime::Handle,
}
impl Held for Cached {
	fn held(&self, key: &AskKey) -> eyre::Result<Option<(serde_json::Value, SystemTime)>> {
		let kept = self.rt.block_on(self.store.cached_query(Scheme::Gop, Key::of(&key.to_string())))?;
		Ok(kept.map(|k| (k.answer, SystemTime::from(k.fetched_at))))
	}

	fn nodes(&self, within: Bbox) -> eyre::Result<Vec<Node>> {
		self.rt.block_on(self.store.gop_nodes(within))
	}

	fn every(&self) -> eyre::Result<Vec<Answered>> {
		self.rt
			.block_on(self.store.query_versions(Scheme::Gop))?
			.into_iter()
			.map(|v| {
				Ok(Answered {
					key: v.request.parse().map_err(|e| eyre::eyre!("gop {}: {:?} is no ask's key: {e}", v.key, v.request))?,
					answer: v.answer,
					at: SystemTime::from(v.fetched_at),
				})
			})
			.collect()
	}
}

pub(crate) fn routes() -> Vec<ApiRoute> {
	use Method as M;
	vec![
		ApiRoute::new(M::GET, "/placement/catalog", USER.needs(Study::Read), catalog),
		ApiRoute::new(M::GET, "/placement/study", SLOW.needs(Study::Read), study),
		ApiRoute::new(M::GET, "/placement/study/quote", SLOW.needs(Study::Spend), quote),
		ApiRoute::new(M::GET, "/placement/study/postal", SLOW.needs(Study::Read), postal),
		ApiRoute::new(M::POST, "/placement/study/pull", PULL.needs(Study::Spend), pull),
		ApiRoute::new(M::POST, "/placement/tiers", SLOW.needs(Study::Read), tiers),
		ApiRoute::new(M::GET, "/placement/studies/{sha}", SLOW.needs(Study::Read), published_study),
		ApiRoute::new(M::GET, "/placement/studies/{sha}/quote", SLOW.needs(Study::Spend), quote_published_study),
		ApiRoute::new(M::GET, "/placement/studies/{sha}/postal", SLOW.needs(Study::Read), published_postal),
		ApiRoute::new(M::POST, "/placement/studies/{sha}/pull", PULL.needs(Study::Spend), pull_published_study),
		ApiRoute::new(M::POST, "/library/studies", USER, publish_study),
		ApiRoute::new(M::GET, "/library/studies", USER, published_studies),
		ApiRoute::new(M::POST, "/library/studies/{sha}/withdraw", USER, withdraw_study),
	]
}

#[derive(Deserialize, JsonSchema)]
struct StudyIn {
	/// The area's slug.
	area: String,
	/// A category version the caller may read: one of theirs, or a released one. None: the area's
	/// grid alone, nothing billed.
	version: Option<i64>,
}

/// How far a pull goes.
#[derive(Deserialize, JsonSchema)]
struct ReachIn {
	/// 20 to 100 by 20: the places each listing is read to; a Via bills what it reads whatever it holds.
	depth: u8,
	/// -2 to 2: the lattice's step × 2^-precision; none, 0. Finer is asked only where a listing was cut short.
	#[serde(default)]
	precision: i8,
}
impl TryFrom<ReachIn> for Reach {
	type Error = Refusal<Code>;

	fn try_from(r: ReachIn) -> Result<Self, Self::Error> {
		let reach = Self {
			depth: r.depth,
			precision: r.precision,
			cut: 0,
		};
		reach.check().map_err(|e| Refusal::new(Code::BadRequest, e.0))?;
		Ok(reach)
	}
}

/// Who answers a pull's listings: one of those this conductor configured (`GET /placement/catalog`).
#[derive(Deserialize, JsonSchema)]
struct ViaIn {
	via: Via,
}

/// What a pull at a reach buys: listings, and each Via's units of them.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "PullQuote")]
struct QuoteDto {
	/// This round's listings, which are certain: whether a quadrant is behind one is known once it is
	/// answered.
	first: usize,
	/// What is held, as it was answered, asked again, and each tile nothing is held of at the mean of
	/// those that are; none when nothing is.
	expected: Option<f64>,
	/// Every tile to the precision, each to the depth.
	at_most: usize,
	/// Each Via configured here, in its own units.
	vias: Vec<PricedDto>,
}

/// What a pull's listings come to in one Via's units.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "PullPriced")]
struct PricedDto {
	via: Via,
	/// What it bills by, plural: Places requests, DataForSEO tasks.
	unit: String,
	/// Tokens a unit, at most.
	price: i64,
	/// Units, as `first`, `expected` and `at_most` are listings; none where `refused` says why it cannot read
	/// the reach.
	units: Option<Searches>,
	refused: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct ShaIn {
	/// A published study's definition id.
	sha: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PublishStudy")]
struct PublishIn {
	/// The area's slug: its geometry is frozen into the study.
	area: String,
	/// The category version it is a study of.
	version: i64,
	/// 1 to 100 characters.
	title: String,
	/// Releases `version` in the same write; without it, the version must be released already.
	release: Option<ReleaseIn>,
}

/// How a version is released: a new listing, or the next version of one of the caller's.
#[derive(Deserialize, JsonSchema)]
#[serde(tag = "as", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(rename = "StudyRelease")]
enum ReleaseIn {
	New {
		title: String,
		about: String,
		notes: String,
		forked_from: Option<i64>,
	},
	Next {
		listing: i64,
		notes: String,
	},
}

#[derive(Deserialize, JsonSchema)]
struct StudiesIn {
	/// A gcid.
	trade: Option<String>,
	country: Option<gbp::Country>,
	/// An area's slug.
	area: Option<String>,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "PublishedStudies")]
struct StudiesDto {
	studies: Vec<PublishedStudyDto>,
}

/// Where a category, applied or staged, is studied.
#[derive(Deserialize, JsonSchema)]
struct TiersIn {
	/// The area's slug.
	area: String,
	/// A gcid.
	trade: String,
	country: gbp::Country,
}

/// How a category files what an area's sweep holds.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "Tiers")]
struct TiersDto {
	/// The trade's, then each additional category's: a competitor is in the first whose search found it.
	tiers: Vec<TierDto>,
	/// What Excluded drops, each with the tier its search would have filed it under.
	excluded: Vec<DroppedDto>,
	/// What a pull at the whole reach (every page, the lattice's own step) lacks.
	lacking: LackingDto,
	/// RFC 3339: the oldest answer behind what is filed; none while nothing is held.
	oldest: Option<String>,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "Tier")]
struct TierDto {
	/// The Google category's name, in the country's language.
	name: String,
	competitors: Vec<PlaceDto>,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "FiledPlace")]
struct PlaceDto {
	/// Google's place id.
	id: String,
	name: String,
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "DroppedPlace")]
struct DroppedDto {
	id: String,
	name: String,
	tier: String,
}

/// Searches a pull lacks.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "Lacking")]
struct LackingDto {
	/// Its first round's, which are certain.
	first: usize,
	/// What is held asked again, each tile nothing is held of at the mean of those that are; none when nothing is.
	expected: Option<f64>,
	at_most: usize,
}

/// The countries placement holds a base for, and who may answer a pull's listings here.
#[derive(JsonSchema, Serialize)]
struct Catalog {
	countries: Vec<Country>,
	vias: Vec<Via>,
}

/// A study's payload as placement serialised it: the home map's overlay reads it.
pub(crate) struct Payload(Bytes);

impl IntoResponse for Payload {
	fn into_response(self) -> Response {
		([(header::CONTENT_TYPE, "application/json")], self.0).into_response()
	}
}

impl OperationOutput for Payload {
	type Inner = Self;

	fn operation_response(_: &mut GenContext, _: &mut Operation) -> Option<Answer> {
		Some(Answer {
			description: "placement's payload, for the map's overlay.".to_owned(),
			// any JSON: the overlay reads it, against the core it was built with
			content: [(
				"application/json".into(),
				MediaType {
					schema: Some(SchemaObject {
						json_schema: ev_lib::api::schemars::json_schema!({}),
						example: None,
						external_docs: None,
					}),
					..MediaType::default()
				},
			)]
			.into_iter()
			.collect(),
			..Answer::default()
		})
	}

	fn inferred_responses(ctx: &mut GenContext, op: &mut Operation) -> Vec<(Option<Status>, Answer)> {
		Self::operation_response(ctx, op).map(|r| (Some(Status::Code(200)), r)).into_iter().collect()
	}
}

/// The countries placement holds a base for, and who may answer a pull's listings here.
///
/// 503 placement not connected.
async fn catalog(State(s): State<ApiState>) -> ApiResult<Json<Catalog>> {
	let p = connected(&s)?;
	Ok(Json(Catalog {
		countries: Country::VARIANTS.to_vec(),
		vias: p.listings.vias(),
	}))
}

/// A study of an area: under a category version the caller may read, or the area's grid alone;
/// never spends. Built on the first read and kept, out of what is held: a study whose searches are
/// not all there opens on what is, and its notice says how many it lacks.
///
/// 404 no such area, or a version the caller may not read; 422 a version of `another_country`, or
/// an area where placement holds no base (`unstudied`); 503 placement not connected.
async fn study(State(s): State<ApiState>, Extension(caller): Extension<Caller>, Params(at): Params<StudyIn>) -> ApiResult<Payload> {
	let p = connected(&s)?.clone();
	let def = define(&s, &caller, &at.area, at.version.map(Of::Version)).await?;
	opened(&s, &p, def).await
}

/// How a category of the caller's files what an area's sweep holds, under the settings given (its
/// head's, or staged ones): each tier's competitors, what Excluded drops, and what a whole pull lacks.
/// Of what is held: never spends, and keeps nothing.
///
/// As a study is refused, and as Apply refuses the settings.
async fn tiers(State(s): State<ApiState>, Extension(caller): Extension<Caller>, Params(at): Params<TiersIn>, Body(b): Body<SettingsIn>) -> ApiResult<Json<TiersDto>> {
	let p = connected(&s)?.clone();
	let key = CategoryKey::try_new(caller.user_id, &at.trade, at.country)?;
	let def = define(&s, &caller, &at.area, Some(Of::Staged(key, Box::new(Settings::from(b))))).await?;
	let filing = blocking(&s.sign_in.panel, &p, None, move |work| {
		gmaps_scan::load(&def)?.filing(
			work,
			Reach {
				depth: gmaps_scan_core::MAX_DEPTH,
				precision: 0,
				cut: 0,
			},
		)
	})
	.await?;
	let oldest = filing
		.competitors
		.iter()
		.chain(&filing.excluded)
		.map(|c| c.fetched_s)
		.min()
		.map(|s| Timestamp::from_second(i64::try_from(s).expect("a fetch time after 1970")).map(|t| t.to_string()))
		.transpose()
		.map_err(|e| eyre::eyre!("a fetch time past jiff's range: {e}"))?;
	Ok(Json(TiersDto {
		tiers: filing
			.tiers
			.iter()
			.map(|t| TierDto {
				name: t.name.clone(),
				competitors: filing
					.competitors
					.iter()
					.filter(|c| c.tier == t.name)
					.map(|c| PlaceDto {
						id: c.id.clone(),
						name: c.name.clone(),
					})
					.collect(),
			})
			.collect(),
		excluded: filing
			.excluded
			.into_iter()
			.map(|c| DroppedDto {
				id: c.id,
				name: c.name,
				tier: c.tier,
			})
			.collect(),
		lacking: LackingDto {
			first: filing.lacking.first,
			expected: filing.lacking.expected,
			at_most: filing.lacking.at_most,
		},
		oldest,
	}))
}

/// A published study, built as a study is: of what is held, nothing bought.
///
/// 404 one the caller may not see; 503 placement not connected.
async fn published_study(State(s): State<ApiState>, Extension(caller): Extension<Caller>, Ids(ShaIn { sha }): Ids<ShaIn>) -> ApiResult<Payload> {
	let p = connected(&s)?.clone();
	let def = s.sign_in.panel.published_study(caller.user_id, &sha, Timestamp::now()).await??.definition;
	opened(&s, &p, def).await
}

/// The postal codes a study's cells are filed under: each one's communes, outline, and the demand
/// its cells put in them. Of what is held, nothing bought.
///
/// As a study is refused, and 422 `unstudied` an area outside France, whose grid files no cell
/// under a postal code.
async fn postal(State(s): State<ApiState>, Extension(caller): Extension<Caller>, Params(at): Params<StudyIn>) -> ApiResult<Json<Postal>> {
	let p = connected(&s)?.clone();
	let def = define(&s, &caller, &at.area, at.version.map(Of::Version)).await?;
	filed(&s, &p, def).await
}

/// A published study's postal codes, as a study's.
async fn published_postal(State(s): State<ApiState>, Extension(caller): Extension<Caller>, Ids(ShaIn { sha }): Ids<ShaIn>) -> ApiResult<Json<Postal>> {
	let p = connected(&s)?.clone();
	let def = s.sign_in.panel.published_study(caller.user_id, &sha, Timestamp::now()).await??.definition;
	filed(&s, &p, def).await
}

async fn filed(s: &ApiState, p: &Placement, def: Definition) -> ApiResult<Json<Postal>> {
	if def.area.country() != Country::FR {
		return Err(Refusal::new(
			Code::Unstudied,
			format!("{} is in {:?}, where no cell is filed under a postal code", def.area.slug(), def.area.country()),
		));
	}
	Ok(Json(blocking(&s.sign_in.panel, p, None, move |work| gmaps_scan::load(&def)?.postal(work)).await?))
}

/// A pull's payload, and when it ended short of its reach, `x-pull-short`: the listings of its last round
/// it did not buy.
pub(crate) struct Pulled {
	payload: Payload,
	short: Option<usize>,
}

impl IntoResponse for Pulled {
	fn into_response(self) -> Response {
		let mut res = self.payload.into_response();
		if let Some(n) = self.short {
			res.headers_mut().insert("x-pull-short", n.into());
		}
		res
	}
}

impl OperationOutput for Pulled {
	type Inner = Self;

	fn operation_response(ctx: &mut GenContext, op: &mut Operation) -> Option<Answer> {
		Payload::operation_response(ctx, op).map(|a| Answer {
			description: "placement's payload, for the map's overlay; `x-pull-short` when the pull ended short of its reach, the listings of its last round it did not buy.".to_owned(),
			..a
		})
	}

	fn inferred_responses(ctx: &mut GenContext, op: &mut Operation) -> Vec<(Option<Status>, Answer)> {
		Self::operation_response(ctx, op).map(|r| (Some(Status::Code(200)), r)).into_iter().collect()
	}
}

/// `def`'s payload: the one kept, else built of what is held and kept.
async fn opened(s: &ApiState, p: &Placement, def: Definition) -> ApiResult<Payload> {
	let slot = p.slot(&def.id());
	let mut slot = slot.lock().await;
	if let Some(built) = &*slot {
		return Ok(Payload(built.clone()));
	}
	let built = built(s, p, def).await?;
	*slot = Some(built.clone());
	Ok(Payload(built))
}

/// What a pull of a study at a reach buys, in listings and in each Via's units, at what a unit costs; never
/// spends.
///
/// As the study is refused, and: 400 a reach past depth 20 to 100 by 20 or precision -2 to 2.
async fn quote(State(s): State<ApiState>, Extension(caller): Extension<Caller>, Params(at): Params<StudyIn>, Params(reach): Params<ReachIn>) -> ApiResult<Json<QuoteDto>> {
	let p = connected(&s)?.clone();
	let def = define(&s, &caller, &at.area, at.version.map(Of::Version)).await?;
	quoted(&s, &p, def, reach.try_into()?).await
}

/// What a pull of a published study at a reach buys, as a study's quote.
async fn quote_published_study(State(s): State<ApiState>, Extension(caller): Extension<Caller>, Ids(ShaIn { sha }): Ids<ShaIn>, Params(reach): Params<ReachIn>) -> ApiResult<Json<QuoteDto>> {
	let p = connected(&s)?.clone();
	let def = s.sign_in.panel.published_study(caller.user_id, &sha, Timestamp::now()).await??.definition;
	quoted(&s, &p, def, reach.try_into()?).await
}

async fn quoted(s: &ApiState, p: &Placement, def: Definition, reach: Reach) -> ApiResult<Json<QuoteDto>> {
	let (prices, since) = s.sign_in.panel.quoted(&def.area, &def.id()).await?;
	let Searches { first, expected, at_most } = blocking(&s.sign_in.panel, p, Some(since), move |work| gmaps_scan::load(&def)?.quote(work, reach)).await?;
	let vias = p
		.listings
		.vias()
		.into_iter()
		.map(|via| {
			let (units, refused) = match gmaps_scan_listing::listing_most(reach.depth, gmaps_scan_core::Fields::Ids, via) {
				Ok(m) => {
					let m = usize::try_from(m.units).expect("a listing's units fit");
					let units = Searches {
						first: first * m,
						expected: expected.map(|e| e * m as f64),
						at_most: at_most * m,
					};
					(Some(units), None)
				}
				Err(r) => (None, Some(r.to_string())),
			};
			PricedDto {
				via,
				unit: gmaps_scan_listing::unit(via).to_owned(),
				price: prices.iter().find(|(v, _)| *v == via).expect("every Via is priced").1,
				units,
				refused,
			}
		})
		.collect();
	Ok(Json(QuoteDto { first, expected, at_most, vias }))
}

/// Builds a study again, buying the listings it lacks at a reach, of the Via named, at the caller's money.
///
/// As the study is refused, and: 400 a reach past depth 20 to 100 by 20 or precision -2 to 2; 402
/// `unaffordable` when the first round may cost more than the balance, nothing bought; 502 what the Via
/// refused, its sentence; 503 a Via not configured here. Past the first round, a listing past the balance
/// ends the pull short of the reach: built of what it bought, and `x-pull-short` the listings of that
/// round it did not. What it bought is charged, and owed back when the pull failed.
async fn pull(
	State(s): State<ApiState>,
	Spends(caller, _): Spends<ListingAsk, Caller>,
	Params(at): Params<StudyIn>,
	Params(reach): Params<ReachIn>,
	Params(ViaIn { via }): Params<ViaIn>,
) -> ApiResult<Pulled> {
	let p = connected(&s)?.clone();
	let def = define(&s, &caller, &at.area, at.version.map(Of::Version)).await?;
	pulled(&s, &caller, &p, def, reach.try_into()?, via).await
}

/// Builds a published study again, buying what it lacks at the caller's money, as a pull does.
async fn pull_published_study(
	State(s): State<ApiState>,
	Spends(caller, _): Spends<ListingAsk, Caller>,
	Ids(ShaIn { sha }): Ids<ShaIn>,
	Params(reach): Params<ReachIn>,
	Params(ViaIn { via }): Params<ViaIn>,
) -> ApiResult<Pulled> {
	let p = connected(&s)?.clone();
	let def = s.sign_in.panel.published_study(caller.user_id, &sha, Timestamp::now()).await??.definition;
	pulled(&s, &caller, &p, def, reach.try_into()?, via).await
}

/// `def` built again, what it lacks at `reach` bought of `via` at `caller`'s money.
async fn pulled(s: &ApiState, caller: &Caller, p: &Placement, def: Definition, reach: Reach, via: Via) -> ApiResult<Pulled> {
	if !p.listings.vias().contains(&via) {
		return Err(Refusal::new(Code::Unavailable, format!("{via} is not configured on this server")));
	}
	let sha = def.id();
	let slot = p.slot(&sha);
	let mut slot = slot.lock().await;
	let held = s.sign_in.panel.pull(caller.payer(), &def.area, via).await??;
	let pulled = match bought(s, p, &def, reach, &held).await {
		Ok(short) => built(s, p, def).await.map(|b| (b, short)),
		Err(e) => Err(e),
	};
	let end = match &pulled {
		Err(_) => End::Failed,
		Ok((_, Some(_))) => End::Short,
		Ok((_, None)) => End::Whole,
	};
	held.paid(&sha, end).await?;
	let (built, short) = pulled?;
	*slot = Some(built.clone());
	Ok(Pulled { payload: Payload(built), short })
}

/// Every listing `def` lacks at `reach`, bought of the pull's Via: it is asked again after each round, since
/// whether a quadrant is behind one is known only once it is answered. Past the first round, the listings of
/// the round the budget did not reach.
async fn bought(s: &ApiState, p: &Placement, def: &Definition, reach: Reach, held: &sa_panel::placement::Pull) -> ApiResult<Option<usize>> {
	let since = held.since(&def.id()).await?;
	let mut asked = std::collections::HashSet::new();
	let refused = |e: BuyError| match e {
		BuyError::Unpaid(why) => Refusal::new(Code::Unaffordable, why),
		BuyError::Refused(why) | BuyError::Run(why) => Refusal::new(Code::BadGateway, why),
		BuyError::Failed(e) => e.wrap_err("buying a study's listing").into(),
	};
	let mut first = true;
	//LOOP: a repeated ask errors, so it ends once placement asks for nothing
	loop {
		let def = def.clone();
		let round = Timestamp::now();
		let asks = blocking(&s.sign_in.panel, p, Some(since), move |work| gmaps_scan::load(&def)?.asks(work, reach)).await?;
		if asks.is_empty() {
			return Ok(None);
		}
		if first {
			held.affords(&asks).map_err(refused)?;
		}
		for (i, a) in asks.iter().enumerate() {
			let key = a.key().to_string();
			// what was bought is answered, so asking it again would never end
			if asked.contains(&key) {
				return Err(eyre::eyre!("placement asked again for {key} once it was bought").into());
			}
			match s.sign_in.panel.listed(&p.listings, a, held.via, round, None, Purse::Pull(held), "a study's listing").await {
				Ok(Some(_)) => {
					asked.insert(key);
				}
				Ok(None) => {} // bought by another since this round began
				Err(BuyError::Unpaid(_)) if !first => return Ok(Some(asks.len() - i)),
				Err(e) => return Err(refused(e)),
			}
		}
		first = false;
	}
}

/// `def` built, serialised, out of what is held.
async fn built(s: &ApiState, p: &Placement, def: Definition) -> ApiResult<Bytes> {
	blocking(&s.sign_in.panel, p, None, move |work| Ok(Bytes::from(serde_json::to_vec(&gmaps_scan::load(&def)?.build(work)?)?))).await
}

/// `then` over the work dir, on a blocking thread: placement reads archives and the queries cache
/// synchronously. An answer fetched before `since` is lacking.
pub(crate) async fn blocking<T: Send + 'static>(panel: &Panel, p: &Placement, since: Option<jiff::Timestamp>, then: impl FnOnce(&Work) -> eyre::Result<T> + Send + 'static) -> ApiResult<T> {
	let held = Cached {
		store: panel.store().clone(),
		rt: tokio::runtime::Handle::current(),
	};
	let dir = p.dir.clone();
	let done = tokio::task::spawn_blocking(move || then(&Work::at(dir, Box::new(held)).since(since.map(SystemTime::from))))
		.await
		.unwrap_or_else(|e| std::panic::resume_unwind(e.into_panic()));
	Ok(done?)
}

/// The circle `area` frames: a point's own, a city's its people's out of the grid (the area built
/// alone, nothing billed).
async fn frame(s: &ApiState, p: &Placement, area: Area) -> ApiResult<(LatLng, f64)> {
	if let Area::Point { center, radius_m, .. } = area {
		return Ok((center, radius_m));
	}
	let alone = Definition { area, category: None };
	blocking(&s.sign_in.panel, p, None, move |work| {
		let built = gmaps_scan::load(&alone)?.build(work)?;
		Ok((
			LatLng {
				lat: built.center[0],
				lng: built.center[1],
			},
			built.radius_m,
		))
	})
	.await
}

/// City `city` (a locality's place id, looked up as `by` pays) as area `slug` frames it under
/// `cover`: the grid's code for its commune, and its circle, to the metre past it.
//@codestyle::skip(swappable-args)
pub(crate) async fn city_frame(s: &ApiState, by: Spender<PlacesRequest, Wallet>, slug: &str, city: &str, cover: Cover) -> ApiResult<(String, sa_places::LatLng, i64)> {
	let p = connected(s)?.clone();
	let l = s.sign_in.panel.locality(by, city).await??;
	let country: Country = l
		.country
		.parse()
		.map_err(|_| Refusal::new(Code::Unstudied, format!("{} is in {}, where nothing is studied", l.name, l.country)))?;
	let at = LatLng {
		lat: l.location.lat,
		lng: l.location.lng,
	};
	let place = blocking(&s.sign_in.panel, &p, None, move |work| gmaps_scan::place_at(country, at, work)).await?;
	let area = Area::City {
		slug: slug.to_owned(),
		country,
		place: place.clone(),
		cover,
	};
	let (center, radius_m) = frame(s, &p, area).await?;
	Ok((place, sa_places::LatLng { lat: center.lat, lng: center.lng }, radius_m.ceil() as i64))
}

pub(crate) fn connected(s: &ApiState) -> ApiResult<&Placement> {
	s.placement.as_ref().ok_or_else(|| Refusal::new(Code::Unavailable, "placement not connected".to_owned()))
}

/// Publishes a study of an area under a category version: on the version's release, or releasing it
/// in the same write. Readable by everyone, for good.
///
/// As a study is refused, and: 400 a title empty or past 100 characters; 409 published already;
/// 422 `unreleased_category`, a version no listing released and no `release`.
async fn publish_study(State(s): State<ApiState>, Extension(caller): Extension<Caller>, Body(b): Body<PublishIn>) -> ApiResult<Created<PublishedStudyDto>> {
	let def = define(&s, &caller, &b.area, Some(Of::Version(b.version))).await?;
	let release = b.release.map(|r| match r {
		ReleaseIn::New { title, about, notes, forked_from } => Release::New(NewListing { title, about, notes, forked_from }),
		ReleaseIn::Next { listing, notes } => Release::Next { listing, notes },
	});
	let published = s.sign_in.panel.publish_study(caller.user_id, &def, b.version, &b.title, release, Timestamp::now()).await??;
	tracing::info!(user_id = %caller.user_id, sha = %published.sha, listing = published.listing, "study published");
	Ok(Created(PublishedStudyDto::of(published)?))
}

/// The published studies the caller may see, of a trade, a country and an area when given.
async fn published_studies(State(s): State<ApiState>, Extension(caller): Extension<Caller>, Params(at): Params<StudiesIn>) -> ApiResult<Json<StudiesDto>> {
	let studies = s.sign_in.panel.published_studies(caller.user_id, at.trade.as_deref(), at.country, at.area.as_deref()).await?;
	Ok(Json(StudiesDto {
		studies: studies.into_iter().map(PublishedStudyDto::of).collect::<eyre::Result<_>>()?,
	}))
}

/// Withdraws a study the caller published: hidden from whoever never used its listing.
async fn withdraw_study(State(s): State<ApiState>, Extension(caller): Extension<Caller>, Ids(ShaIn { sha }): Ids<ShaIn>) -> ApiResult<NoContent> {
	s.sign_in.panel.withdraw_study(caller.user_id, &sha, Timestamp::now()).await??;
	tracing::info!(user_id = %caller.user_id, %sha, "published study withdrawn");
	Ok(NoContent)
}

/// What a study is of.
enum Of {
	/// A category version the caller may read.
	Version(i64),
	/// A category of the caller's as staged, never applied.
	Staged(CategoryKey, Box<Settings>),
}

/// The study of `area` under `of`, as the conductor's own areas, the caller's reading of a version
/// and Apply's check of staged settings say it: the one function every study's definition is built by.
async fn define(s: &ApiState, caller: &Caller, area: &str, of: Option<Of>) -> ApiResult<Definition> {
	let area = s.sign_in.panel.area(area).await?.ok_or_else(|| Refusal::new(Code::NotFound, "not found"))?;
	let unstudied = || Refusal::new(Code::Unstudied, format!("{} is in {}, where nothing is studied", area.name, area.country));
	let of_area: gbp::Country = area.country.parse().map_err(|_| unstudied())?;
	let another = |what: &str, of: gbp::Country| Refusal::new(Code::AnotherCountry, format!("{what} is of {of}, not {of_area}, where {} is", area.name));
	// no Country: none of placement's bases
	let country = || of_area.as_str().parse::<Country>().map_err(|_| unstudied());
	let category = match of {
		None => None,
		Some(Of::Version(id)) => {
			let v = s.sign_in.panel.version(caller.user_id, id).await??;
			if v.country != of_area {
				return Err(another(&format!("version {id}"), v.country));
			}
			Some(v.category(country()?)?)
		}
		Some(Of::Staged(key, settings)) => {
			if key.country != of_area {
				return Err(another(key.trade.id, key.country));
			}
			Some(settings.study(key, country()?)?)
		}
	};
	let country = country()?;
	let def = Definition {
		area: placed(area, country),
		category,
	};
	def.check().map_err(|e| eyre::eyre!("the conductor built a definition placement refuses: {e}"))?;
	Ok(def)
}

/// One of the conductor's areas, as placement reads it.
fn placed(area: sa_panel::areas::Area, country: Country) -> Area {
	match area.mode {
		Mode::City { place, cover } => Area::City {
			slug: area.slug,
			country,
			place,
			cover,
		},
		Mode::Point => Area::Point {
			slug: area.slug,
			country,
			center: LatLng {
				lat: area.center.lat,
				lng: area.center.lng,
			},
			radius_m: area.radius_m as f64,
			sampling: Sampling::Lattice,
		},
	}
}
