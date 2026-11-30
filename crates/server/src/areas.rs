//! Areas (`sa_panel::areas`): geography, everyone's, under `/api/v1`. The kit's list of the
//! caller's GBPs by one stays `kit`'s.

use axum::{Extension, Json, extract::State, http::Method};
use ev_lib::api::{Body, Ids, JsonSchema, Params, Refusal};
use gmaps_optimal_placement_core::Cover;
use jiff::Timestamp;
use sa_core::prices::{PlacesRequest, Spender, Spends};
use sa_panel::{
	Panel,
	areas::{Area, Mode, NewArea},
};
use sa_places::{LatLng, Locality, Viewport};
use serde::{Deserialize, Serialize};

use crate::{
	api::{ApiResult, Code},
	gmbs::{SuggestionDto, SuggestionsDto},
	http::{ApiRoute, ApiState, USER},
	signin::Caller,
};

#[derive(Clone, Copy, Debug, JsonSchema, Serialize)]
#[schemars(rename = "Viewport")]
pub(crate) struct ViewportDto {
	pub south: f64,
	pub west: f64,
	pub north: f64,
	pub east: f64,
}

#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "Area")]
pub(crate) struct AreaDto {
	pub slug: String,
	pub name: String,
	/// ISO 3166-1 alpha-2.
	pub country: String,
	/// A city's: its frame, out of the grid.
	pub center: LatLng,
	pub radius_m: i64,
	/// The locality's place it was drawn from: a point's outline to see it by, a city's own.
	pub city: Option<String>,
	pub mode: ModeDto,
	/// A city's: the grid's code for its commune.
	pub place: Option<String>,
	/// Metres between its lattice's nodes; null: read off the people under it, a city's shared by
	/// every study of it.
	pub step_m: Option<u32>,
}

/// What a study of an area stands on: a city's lattice, shared by every study of the city and framed
/// by its people (`core` about its centre, `hull` about any), or a point's own.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "AreaMode")]
pub(crate) enum ModeDto {
	Core,
	Hull,
	Point,
}

impl From<&gmaps_optimal_placement_core::Area> for ModeDto {
	fn from(a: &gmaps_optimal_placement_core::Area) -> Self {
		match a {
			gmaps_optimal_placement_core::Area::City { cover: Cover::Core, .. } => Self::Core,
			gmaps_optimal_placement_core::Area::City { cover: Cover::Hull, .. } => Self::Hull,
			gmaps_optimal_placement_core::Area::Point { .. } => Self::Point,
		}
	}
}

impl From<&Mode> for ModeDto {
	fn from(m: &Mode) -> Self {
		match m {
			Mode::City { cover: Cover::Core, .. } => Self::Core,
			Mode::City { cover: Cover::Hull, .. } => Self::Hull,
			Mode::Point => Self::Point,
		}
	}
}

#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "Areas")]
pub(crate) struct AreasDto {
	pub areas: Vec<AreaDto>,
}

/// A city's circle is its people's, never sent: the grid frames it.
#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "PutArea")]
#[serde(tag = "mode", rename_all = "lowercase", deny_unknown_fields)]
pub(crate) enum PutAreaDto {
	Core {
		name: String,
		/// A locality's place id, from `/kit/cities`.
		city: String,
	},
	Hull {
		name: String,
		city: String,
	},
	Point {
		name: String,
		center: LatLng,
		radius_m: i64,
		/// A locality's place id, from `/kit/cities`: an outline to see the circle by.
		city: Option<String>,
	},
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FrameIn {
	/// A locality's place id, from `/kit/cities`.
	city: String,
	cover: Cover,
}

/// A city's circle as the grid frames it, before it is saved.
#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "AreaFrame")]
pub(crate) struct FrameDto {
	/// The grid's code for the commune.
	place: String,
	center: LatLng,
	radius_m: i64,
}

#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "Locality")]
pub(crate) struct LocalityDto {
	pub place_id: String,
	pub name: String,
	pub location: LatLng,
	pub viewport: ViewportDto,
	/// ISO 3166-1 alpha-2.
	pub country: String,
}

impl From<Viewport> for ViewportDto {
	fn from(v: Viewport) -> Self {
		Self {
			south: v.south,
			west: v.west,
			north: v.north,
			east: v.east,
		}
	}
}

impl From<Area> for AreaDto {
	fn from(a: Area) -> Self {
		Self {
			slug: a.slug,
			name: a.name,
			country: a.country,
			center: a.center,
			radius_m: a.radius_m,
			city: a.city,
			mode: (&a.mode).into(),
			place: match a.mode {
				Mode::City { place, .. } => Some(place),
				Mode::Point => None,
			},
			step_m: a.step_m,
		}
	}
}

impl From<Locality> for LocalityDto {
	fn from(l: Locality) -> Self {
		Self {
			place_id: l.place_id,
			name: l.name,
			location: l.location,
			viewport: l.viewport.into(),
			country: l.country,
		}
	}
}

pub(crate) fn routes() -> Vec<ApiRoute> {
	use Method as M;
	vec![
		ApiRoute::new(M::GET, "/areas", USER, areas),
		ApiRoute::new(M::GET, "/areas/{slug}", USER, area),
		ApiRoute::new(M::PUT, "/areas/{slug}", USER, put_area),
		ApiRoute::new(M::PUT, "/areas/{slug}/step", USER, put_step),
		ApiRoute::new(M::GET, "/areas/{slug}/frame", USER, frame),
		ApiRoute::new(M::GET, "/kit/cities", USER, cities),
		ApiRoute::new(M::GET, "/kit/cities/{place_id}", USER, city),
		ApiRoute::new(M::GET, "/kit/locality", USER, locality),
	]
}

/// A path's area.
#[derive(Deserialize, JsonSchema)]
pub(crate) struct SlugIn {
	#[schemars(pattern(sa_core::ids::SLUG_PATTERN))]
	pub(crate) slug: String,
}

#[derive(Deserialize, JsonSchema)]
struct PlaceIn {
	place_id: String,
}

/// Every area, everyone's.
async fn areas(State(panel): State<Panel>) -> ApiResult<Json<AreasDto>> {
	Ok(Json(AreasDto {
		areas: panel.areas().await?.into_iter().map(Into::into).collect(),
	}))
}

/// The area `slug`.
async fn area(State(panel): State<Panel>, Ids(SlugIn { slug }): Ids<SlugIn>) -> ApiResult<Json<AreaDto>> {
	Ok(Json(panel.area(&slug).await?.ok_or_else(|| Refusal::new(Code::NotFound, "not found"))?.into()))
}

/// Draws the area `slug`: a city, its circle the grid's frame of its people, or a circle around a
/// point; its country its city's, else its centre's (Places, paid by the caller); over what it was
/// if the caller drew it.
///
/// 400 a centre in no country, or a circle past what a study frames; 409 someone else's area; 422 a
/// city where placement holds no base (`unstudied`); 503 a city while placement is not connected.
async fn put_area(State(s): State<ApiState>, Spends(caller, by): Spends<PlacesRequest, Caller>, Ids(SlugIn { slug }): Ids<SlugIn>, Body(b): Body<PutAreaDto>) -> ApiResult<Json<AreaDto>> {
	let new = match b {
		PutAreaDto::Point { name, center, radius_m, city } => NewArea {
			name,
			center,
			radius_m,
			city,
			mode: Mode::Point,
		},
		PutAreaDto::Core { name, city } => city_area(&s, by, &slug, name, city, Cover::Core).await?,
		PutAreaDto::Hull { name, city } => city_area(&s, by, &slug, name, city, Cover::Hull).await?,
	};
	let area = s.sign_in.panel.put_area(by, &slug, new, Timestamp::now()).await??;
	tracing::info!(user_id = %caller.user_id, slug, "area drawn");
	Ok(Json(area.into()))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PutStep")]
pub(crate) struct StepIn {
	/// Metres, a multiple of 100 up to 10 km; null: read off the people under the area.
	step_m: Option<u32>,
}

/// The area `slug`'s lattice at a step of its own, or back on the one read off its people. A study of
/// one at a step of its own shares no search with another, and each is sold at the unshared premium.
///
/// 400 a step that is no multiple of 100 m up to 10 km; 404 no such area; 409 someone else's area.
async fn put_step(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Ids(SlugIn { slug }): Ids<SlugIn>, Body(StepIn { step_m }): Body<StepIn>) -> ApiResult<Json<AreaDto>> {
	let area = panel.put_step(caller.user_id, &slug, step_m).await??;
	tracing::info!(user_id = %caller.user_id, slug, ?step_m, "area stepped");
	Ok(Json(area.into()))
}

async fn city_area(s: &ApiState, by: Spender<PlacesRequest>, slug: &str, name: String, city: String, cover: Cover) -> ApiResult<NewArea> {
	let (place, center, radius_m) = crate::placement::city_frame(s, by, slug, &city, cover).await?;
	Ok(NewArea {
		name,
		center,
		radius_m,
		city: Some(city),
		mode: Mode::City { place, cover },
	})
}

/// The circle the grid frames city `city` by under `cover`, as area `slug` would be saved (Places,
/// paid by the caller).
///
/// As a city's area is refused.
async fn frame(State(s): State<ApiState>, Spends(_, by): Spends<PlacesRequest, Caller>, Ids(SlugIn { slug }): Ids<SlugIn>, Params(q): Params<FrameIn>) -> ApiResult<Json<FrameDto>> {
	let (place, center, radius_m) = crate::placement::city_frame(&s, by, &slug, &q.city, q.cover).await?;
	Ok(Json(FrameDto { place, center, radius_m }))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Typed {
	/// What is typed so far.
	input: String,
}

/// Cities and towns what is typed may be heading for, in the countries served (Places
/// Autocomplete, paid by the caller).
async fn cities(State(panel): State<Panel>, Spends(_, by): Spends<PlacesRequest, Caller>, Params(q): Params<Typed>) -> ApiResult<Json<SuggestionsDto>> {
	let found = panel.cities(by, &q.input).await??;
	Ok(Json(SuggestionsDto {
		suggestions: found
			.into_iter()
			.map(|s| SuggestionDto {
				place_id: s.place_id,
				main: s.main,
				secondary: s.secondary,
			})
			.collect(),
	}))
}

/// The place a suggestion is: its point and the rectangle that frames it (Places, paid by
/// the caller).
async fn city(State(panel): State<Panel>, Spends(_, by): Spends<PlacesRequest, Caller>, Ids(PlaceIn { place_id }): Ids<PlaceIn>) -> ApiResult<Json<LocalityDto>> {
	Ok(Json(panel.locality(by, &place_id).await??.into()))
}

/// The city or town a point lies in (Geocoding, paid by the caller). 404 outside any.
async fn locality(State(panel): State<Panel>, Spends(_, by): Spends<PlacesRequest, Caller>, Params(at): Params<LatLng>) -> ApiResult<Json<LocalityDto>> {
	Ok(Json(panel.locality_at(by, at).await??.ok_or_else(|| Refusal::new(Code::NotFound, "not found"))?.into()))
}
