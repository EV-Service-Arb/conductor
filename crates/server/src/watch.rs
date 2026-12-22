//! A GBP's watch (`sa_panel::watch`): what each source last read of it on Google, and the Business Profile reads,
//! every gmail due one in turn. review_archive's walks are followed with its other feeds (`crate::tokens`).

use std::time::Duration;

use axum::{Extension, Json, extract::State, http::Method};
use ev_lib::api::{Ids, JsonSchema};
use jiff::Timestamp;
use sa_panel::{
	Panel,
	watch::{BusinessProfile, Read, Standing},
};
use serde::Serialize;
use tokio::sync::watch;

use crate::{
	api::{ApiResult, Id},
	http::{ApiRoute, USER},
	signin::Caller,
};

/// How often the gmails due a Business Profile read are looked for.
const BUSINESS_EVERY: Duration = Duration::from_secs(10 * 60);

/// What a source last read of a GBP on Google.
#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "WatchRead")]
pub struct ReadDto {
	pub standing: Standing,
	pub read_at: Timestamp,
}

impl From<Read> for ReadDto {
	fn from(r: Read) -> Self {
		Self {
			standing: r.standing,
			read_at: r.read_at,
		}
	}
}

/// `GET /gmbs/{id}/watch`.
#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "Watch")]
pub struct WatchDto {
	/// review_archive's last walk of its place; none until one read it.
	pub walk: Option<ReadDto>,
	/// Its gmail's last Business Profile read of it; none until one answered.
	pub business: Option<ReadDto>,
	/// What Google refused its gmail's last Business Profile read.
	pub business_error: Option<String>,
}

pub(crate) fn routes() -> Vec<ApiRoute> {
	vec![ApiRoute::new(Method::GET, "/gmbs/{id}/watch", USER, gmb_watch)]
}

/// What Google showed of the GBP when each source last read it.
async fn gmb_watch(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Ids(Id { id: gmb }): Ids<Id<i64>>) -> ApiResult<Json<WatchDto>> {
	let w = panel.watch_of(caller.user_id, gmb).await??;
	Ok(Json(WatchDto {
		walk: w.walk.map(Into::into),
		business: w.business.map(Into::into),
		business_error: w.business_error,
	}))
}

/// Reads each gmail due its Business Profile until `shutdown` turns true; a replica's are upstream's. Nothing here
/// ends `serve`.
pub async fn run(panel: Panel, shutdown: watch::Receiver<bool>) {
	if panel.upstream().is_some() {
		return;
	}
	crate::every(BUSINESS_EVERY, shutdown, "reading the gmails' Business Profiles", || async {
		for gmail in panel.watch_business_due(Timestamp::now()).await? {
			// ours: the others are read all the same
			if let Err(e) = panel.watch_business(gmail, &BusinessProfile, Timestamp::now()).await {
				crate::report(&e, "reading a gmail's Business Profile");
			}
		}
		Ok(())
	})
	.await;
}
