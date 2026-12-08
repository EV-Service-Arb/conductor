//! `/me/layouts`: the caller's own arrangement of a page's dock, per width band (`sa_panel::layouts`).

use axum::{Extension, Json, extract::State, http::Method, response::NoContent};
use ev_lib::api::{Body, Ids, JsonSchema};
use jiff::Timestamp;
use sa_panel::{
	Panel,
	layouts::{Band, Dock},
};
use serde::{Deserialize, Serialize};

use crate::{
	api::ApiResult,
	http::{ApiRoute, USER},
	signin::Caller,
};

/// `GET /me/layouts/{dock}`: tilers' layout JSON per band; `null`, the page's seed there.
#[derive(Debug, Default, JsonSchema, Serialize)]
#[schemars(rename = "DockLayouts")]
pub struct DockLayoutsDto {
	pub sm: Option<String>,
	pub md: Option<String>,
	pub xl: Option<String>,
}

/// `PUT /me/layouts/{dock}/{band}`.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "DockLayout")]
pub struct DockLayoutDto {
	/// tilers' layout JSON.
	pub layout: String,
}

#[derive(Deserialize, JsonSchema)]
struct DockIn {
	dock: Dock,
}

#[derive(Deserialize, JsonSchema)]
struct BandIn {
	dock: Dock,
	band: Band,
}

pub(crate) fn routes() -> Vec<ApiRoute> {
	use Method as M;
	vec![
		ApiRoute::new(M::GET, "/me/layouts/{dock}", USER, layouts),
		ApiRoute::new(M::PUT, "/me/layouts/{dock}/{band}", USER, save_layout),
		ApiRoute::new(M::DELETE, "/me/layouts/{dock}", USER, reset_layouts),
	]
}

/// The caller's arrangements of the dock, by band.
async fn layouts(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Ids(DockIn { dock }): Ids<DockIn>) -> ApiResult<Json<DockLayoutsDto>> {
	let mut out = DockLayoutsDto::default();
	for (band, layout) in panel.layouts(caller.user_id, dock).await? {
		*match band {
			Band::Sm => &mut out.sm,
			Band::Md => &mut out.md,
			Band::Xl => &mut out.xl,
		} = Some(layout);
	}
	Ok(Json(out))
}

/// Keeps the caller's arrangement of the dock in `band`.
async fn save_layout(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Ids(BandIn { dock, band }): Ids<BandIn>, Body(b): Body<DockLayoutDto>) -> ApiResult<NoContent> {
	panel.save_layout(caller.user_id, dock, band, &b.layout, Timestamp::now()).await??;
	Ok(NoContent)
}

/// The dock back to the page's seed, in every band.
async fn reset_layouts(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Ids(DockIn { dock }): Ids<DockIn>) -> ApiResult<NoContent> {
	panel.reset_layouts(caller.user_id, dock).await?;
	Ok(NoContent)
}
