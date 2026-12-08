//! The caller's premises (`sa_panel::premises`): units on a street a GBP of any trade could sit at.

use axum::{Extension, Json, extract::State, http::Method, response::NoContent};
use ev_lib::api::{Body, Created, Ids, JsonSchema};
use jiff::Timestamp;
use sa_panel::{
	Panel,
	premises::{Premises, Spec},
};
use sa_places::LatLng;
use serde::{Deserialize, Serialize};

use crate::{
	api::{ApiResult, Id},
	http::{ApiRoute, USER},
	signin::Caller,
};

#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "Premises")]
pub(crate) struct PremisesDto {
	pub id: i64,
	pub name: String,
	pub at: LatLng,
	pub note: Option<String>,
	/// RFC 3339.
	pub created_at: String,
}

#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "PremisesList")]
pub(crate) struct ListDto {
	pub premises: Vec<PremisesDto>,
}

/// A premises as said: its name (1–100 characters), where it is, and a note (≤ 1000; empty is none).
#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "PremisesSpec")]
#[serde(deny_unknown_fields)]
pub(crate) struct SpecDto {
	name: String,
	at: LatLng,
	note: Option<String>,
}

impl From<SpecDto> for Spec {
	fn from(s: SpecDto) -> Self {
		Self {
			name: s.name,
			at: s.at,
			note: s.note,
		}
	}
}

impl From<Premises> for PremisesDto {
	fn from(p: Premises) -> Self {
		Self {
			id: p.id,
			name: p.spec.name,
			at: p.spec.at,
			note: p.spec.note,
			created_at: p.created_at.to_string(),
		}
	}
}

pub(crate) fn routes() -> Vec<ApiRoute> {
	use Method as M;
	vec![
		ApiRoute::new(M::GET, "/premises", USER, premises),
		ApiRoute::new(M::POST, "/premises", USER, add_premises),
		ApiRoute::new(M::PUT, "/premises/{id}", USER, set_premises),
		ApiRoute::new(M::DELETE, "/premises/{id}", USER, delete_premises),
	]
}

/// The caller's premises, by name.
async fn premises(State(panel): State<Panel>, Extension(caller): Extension<Caller>) -> ApiResult<Json<ListDto>> {
	Ok(Json(ListDto {
		premises: panel.premises(caller.user_id).await?.into_iter().map(Into::into).collect(),
	}))
}

/// Adds a premises of the caller's.
async fn add_premises(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Body(b): Body<SpecDto>) -> ApiResult<Created<PremisesDto>> {
	let added = panel.add_premises(caller.user_id, b.into(), Timestamp::now()).await??;
	tracing::info!(user_id = %caller.user_id, premises = added.id, "premises added");
	Ok(Created(added.into()))
}

/// Says a premises of the caller's anew: its name, where it is, its note.
async fn set_premises(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Ids(Id { id }): Ids<Id<i64>>, Body(b): Body<SpecDto>) -> ApiResult<Json<PremisesDto>> {
	Ok(Json(panel.set_premises(caller.user_id, id, b.into()).await??.into()))
}

/// Deletes a premises of the caller's.
async fn delete_premises(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Ids(Id { id }): Ids<Id<i64>>) -> ApiResult<NoContent> {
	panel.delete_premises(caller.user_id, id).await??;
	tracing::info!(user_id = %caller.user_id, premises = id, "premises deleted");
	Ok(NoContent)
}
