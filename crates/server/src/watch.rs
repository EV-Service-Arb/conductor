//! A GBP's watch (`sa_panel::watch`): what each source last read of it on Google, and the Business Profile reads,
//! every gmail due one in turn. review_archive's walks are followed with its other feeds (`crate::tokens`).

use std::time::Duration;

use axum::{Extension, Json, extract::State, http::Method};
use ev_lib::api::Ids;
use jiff::Timestamp;
use sa_panel::{
	Panel,
	watch::{BusinessProfile, Watch},
};
use tokio::sync::watch;

use crate::{
	api::{ApiResult, Id},
	http::{ApiRoute, USER},
	signin::Caller,
};

/// How often the gmails due a Business Profile read are looked for.
const LOOK_EVERY: Duration = Duration::from_secs(10 * 60);

/// Reads each gmail due its Business Profile until `shutdown` turns true; a replica's are upstream's. Nothing here
/// ends `serve`.
pub async fn run(panel: Panel, shutdown: watch::Receiver<bool>) {
	if panel.upstream().is_some() {
		return;
	}
	crate::every(LOOK_EVERY, shutdown, "reading the gmails' Business Profiles", || async {
		for gmail in panel.watch_business_due(Timestamp::now()).await? {
			if let Err(e) = panel.watch_business(gmail, &BusinessProfile, Timestamp::now()).await {
				crate::report(&e, "reading a gmail's Business Profile"); // one gmail's failure leaves the rest read
			}
		}
		Ok(())
	})
	.await;
}

pub(crate) fn routes() -> Vec<ApiRoute> {
	vec![ApiRoute::new(Method::GET, "/gmbs/{id}/watch", USER, gmb_watch)]
}

/// What Google showed of the GBP when each source last read it.
async fn gmb_watch(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Ids(Id { id: gmb }): Ids<Id<i64>>) -> ApiResult<Json<Watch>> {
	Ok(Json(panel.watch_of(caller.user_id, gmb).await??))
}
