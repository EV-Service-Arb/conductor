//! The queries cache's buy over HTTP (`sa_core::queries_cache`), for the person review_archive
//! serves: bounded as ingest is, and rate-limited per client at the edge.
//!
//! ```text
//! POST /api/queries_cache/places/{key}/buy   BuyBody, x-sa-assertion → 200 {answer} | BuyRefused
//! ```

use std::sync::Arc;

use axum::{
	Json, Router,
	body::{Body, to_bytes},
	error_handling::HandleErrorLayer,
	extract::{Path, State},
	http::{HeaderMap, StatusCode},
	response::{IntoResponse, Response},
	routing::post,
};
use jiff::Timestamp;
use sa_core::queries_cache::{BuyBody, BuyRefused, Key};
use sa_panel::Panel;
use tower::{BoxError, ServiceBuilder};
use tower_http::timeout::{RequestBodyTimeoutLayer, TimeoutLayer};

use crate::{
	http::Limits,
	ingest::{body_error, error},
};

/// A buy is one Places request.
const MAX_BODY: usize = 64 * 1024;

pub(crate) fn routes(panel: Panel, limits: &Limits, vouchers: Option<sa_auth::Keys>) -> Router {
	let layers = ServiceBuilder::new()
		.layer(HandleErrorLayer::new(|_: BoxError| async { error(StatusCode::SERVICE_UNAVAILABLE, "busy, try again") }))
		.load_shed()
		.concurrency_limit(limits.max_concurrent)
		.layer(TimeoutLayer::with_status_code(StatusCode::REQUEST_TIMEOUT, limits.request_timeout))
		.layer(RequestBodyTimeoutLayer::new(limits.body_timeout));
	Router::new()
		.route("/api/queries_cache/places/{key}/buy", post(buy).layer(layers))
		.with_state((panel, vouchers.map(Arc::new)))
}

/// A Places request bought, or served as kept, for the person the conductor's assertion on
/// review_archive's request names (`sa_auth::vouched`): theirs the keys, theirs the tokens.
async fn buy(State((panel, vouchers)): State<(Panel, Option<Arc<sa_auth::Keys>>)>, Path(key): Path<String>, headers: HeaderMap, body: Body) -> Response {
	let refuse = |refused: BuyRefused| {
		let status = match refused {
			BuyRefused::Invalid { .. } => StatusCode::BAD_REQUEST,
			BuyRefused::Unauthenticated { .. } => StatusCode::UNAUTHORIZED,
			BuyRefused::Unpaid { .. } => StatusCode::PAYMENT_REQUIRED,
			BuyRefused::Places { .. } => StatusCode::BAD_GATEWAY,
			BuyRefused::Unbought | BuyRefused::Unavailable { .. } => StatusCode::SERVICE_UNAVAILABLE,
		};
		(status, Json(refused)).into_response()
	};
	let unauthenticated = |why: String| refuse(BuyRefused::Unauthenticated { why });
	let body = match to_bytes(body, MAX_BODY).await {
		Ok(b) => b,
		Err(e) => return body_error(e, MAX_BODY),
	};
	let key: Key = match key.parse() {
		Ok(k) => k,
		Err(e) => return refuse(BuyRefused::Invalid { why: e.0 }),
	};
	let Some(vouchers) = vouchers else {
		return unauthenticated("this conductor signs no assertion for a service to hand back".into());
	};
	let Some(token) = headers.get(sa_auth::HEADER).and_then(|t| t.to_str().ok()) else {
		return unauthenticated(format!("no {}", sa_auth::HEADER));
	};
	let user = match sa_auth::vouched(&vouchers, token, sa_auth::Service::ReviewArchive, Timestamp::now().as_second()) {
		Ok(user) => user,
		Err(e) => return unauthenticated(format!("the assertion is refused: {e}")),
	};
	let user_id: uuid::Uuid = user.sub.parse().expect("the conductor signs a person's user id as their sub");
	let body: BuyBody = match serde_json::from_slice(&body) {
		Ok(b) => b,
		Err(e) => return refuse(BuyRefused::Invalid { why: format!("not a buy: {e}") }),
	};
	if Key::of(&body.request) != key {
		return refuse(BuyRefused::Invalid {
			why: "the key is not the request's SHA-256".into(),
		});
	}
	match panel.buy_for(user_id, &body).await {
		Ok(Ok(answer)) => Json(serde_json::json!({ "answer": answer })).into_response(),
		Ok(Err(refused)) => refuse(refused),
		Err(e) => {
			crate::report(&e, "a buy of the queries cache");
			error(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
		}
	}
}
