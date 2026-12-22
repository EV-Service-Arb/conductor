//! A person's API key: made on their account page and shown once, then their bearer on `/api/v1`, the forward and
//! `/mcp`, held by its level at the gate as every bearer is.

use axum::{
	Router,
	body::{Body, to_bytes},
	http::{Method, Request, StatusCode, header},
};
use jiff::Timestamp;
use sa_panel::{
	import::Export,
	scope::{Change, Lifecycle},
	testing::{TestDb, operator, panel},
};
use sa_server::{
	concierge::DevIdentity,
	testing::{self, Browser, Mcp, mcp_grant},
};
use serde_json::{Value, json};
use tower::ServiceExt;

const PLUMBER: &str = "/api/v1/categories/gcid:plumber/FR";

/// `method uri` with `bearer` and nothing of a browser's: no cookie, no CSRF.
async fn keyed(app: &Router, bearer: &str, method: Method, uri: &str, body: Option<Value>, extra: &[(&str, &str)]) -> (StatusCode, Value) {
	let mut req = Request::builder().method(method).uri(uri).header(header::AUTHORIZATION, format!("Bearer {bearer}"));
	if body.is_some() {
		req = req.header(header::CONTENT_TYPE, "application/json");
	}
	for (k, v) in extra {
		req = req.header(*k, *v);
	}
	let res = app.clone().oneshot(req.body(body.map_or(Body::empty(), |b| Body::from(b.to_string()))).unwrap()).await.unwrap();
	let status = res.status();
	let bytes = to_bytes(res.into_body(), 1 << 20).await.unwrap();
	(status, serde_json::from_slice(&bytes).unwrap_or(Value::Null)) // 204s carry no JSON; callers assert on the status first
}

fn category() -> Value {
	json!({ "keywords": [{ "text": "plombier", "weight": 1.0 }], "additional": [], "excluded": { "words": [], "types": [] }, "demand": null })
}

async fn imported(panel: &sa_panel::Panel) {
	panel
		.import_review_archive(Export {
			people: vec![],
			gmails: vec![],
			gmbs: vec![],
			ledger: vec![],
			kickbacks: vec![],
		})
		.await
		.unwrap()
		.unwrap();
}

#[tokio::test]
async fn a_key_acts_as_its_person_held_by_its_level() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (base, _) = testing::upstream(Router::new()).await;
	let app = testing::app(panel.clone(), operator(), &base);
	imported(&panel).await;
	let mut user = Browser::default();
	user.sign_in(&app).await;

	let (status, made) = user.call(&app, Method::POST, "/api/v1/me/keys", Some(json!({ "name": "n8n", "approval": "ask" }))).await;
	assert_eq!(status, StatusCode::OK, "{made}");
	let key = made["key"].as_str().unwrap().to_owned();
	assert!(key.starts_with("sa_key_"), "{key}");
	let (_, listed) = user.call(&app, Method::GET, "/api/v1/me/keys", None).await;
	assert_eq!(listed["keys"][0]["name"], "n8n");
	assert_eq!(listed["keys"][0]["tail"], key[key.len() - 4..]);
	assert!(!listed.to_string().contains(&key), "never shown again: {listed}");
	let id = listed["keys"][0]["id"].as_str().unwrap().to_owned();

	let (status, me) = keyed(&app, &key, Method::GET, "/api/v1/me", None, &[]).await;
	assert_eq!(status, StatusCode::OK);
	assert_eq!(me["email"], "dev@localhost");
	let (status, body) = keyed(&app, &key, Method::PUT, &format!("{PLUMBER}?head=none"), Some(category()), &[]).await;
	assert!(status.is_success(), "a bearer's write needs no CSRF: {status} {body}");

	let (status, held) = keyed(&app, &key, Method::DELETE, PLUMBER, None, &[]).await;
	assert_eq!(status, StatusCode::FORBIDDEN, "{held}");
	assert_eq!(held["code"], "held", "{held}");
	assert!(held["error"].as_str().unwrap().contains("x-sa-confirmed"), "it says how to confirm: {held}");
	let (_, categories) = keyed(&app, &key, Method::GET, "/api/v1/categories", None, &[]).await;
	assert_eq!(categories["categories"].as_array().unwrap().len(), 1, "nothing ran: {categories}");
	let (status, body) = keyed(&app, &key, Method::DELETE, PLUMBER, None, &[("x-sa-confirmed", "true")]).await;
	assert!(status.is_success(), "confirmed, it runs: {status} {body}");

	let (status, _) = keyed(&app, &key, Method::GET, "/api/v1/me/keys", None, &[]).await;
	assert_eq!(status, StatusCode::FORBIDDEN, "a key never manages keys");
	let (status, _) = keyed(&app, &key, Method::POST, "/api/v1/me/keys", Some(json!({ "name": "more", "approval": "act" })), &[]).await;
	assert_eq!(status, StatusCode::FORBIDDEN, "nor makes one");

	let (status, _) = user.call(&app, Method::PUT, &format!("/api/v1/me/keys/{id}"), Some(json!({ "approval": "act" }))).await;
	assert!(status.is_success());
	keyed(&app, &key, Method::PUT, &format!("{PLUMBER}?head=none"), Some(category()), &[]).await;
	let (status, body) = keyed(&app, &key, Method::DELETE, PLUMBER, None, &[]).await;
	assert!(status.is_success(), "at act nothing is held: {status} {body}");

	let (init, client) = Mcp::initialize(&app, &key, json!({})).await;
	assert!(init["result"]["protocolVersion"].is_string(), "{init}");
	let (status, listed) = client.rpc(&app, "tools/list", json!({})).await;
	assert_eq!(status, StatusCode::OK, "{listed}");

	let (status, _) = user.send(&app, Method::DELETE, &format!("/api/v1/me/keys/{id}"), &[], true).await;
	assert!(status.is_success());
	let (status, _) = keyed(&app, &key, Method::GET, "/api/v1/me", None, &[]).await;
	assert_eq!(status, StatusCode::UNAUTHORIZED, "revoked");
	let (_, listed) = user.call(&app, Method::GET, "/api/v1/me/keys", None).await;
	assert_eq!(listed["keys"], json!([]));
}

/// The level was asked only by the agents' tools: an MCP grant's bearer called the REST routes past it.
#[tokio::test]
async fn an_mcp_grants_bearer_is_held_on_rest_too() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (base, _) = testing::upstream(Router::new()).await;
	let app = testing::app(panel.clone(), operator(), &base);
	imported(&panel).await;
	let bearer = mcp_grant(&app, "ask").await.access;
	keyed(&app, &bearer, Method::PUT, &format!("{PLUMBER}?head=none"), Some(category()), &[]).await;
	let (status, held) = keyed(&app, &bearer, Method::DELETE, PLUMBER, None, &[]).await;
	assert_eq!(status, StatusCode::FORBIDDEN, "{held}");
	assert_eq!(held["code"], "held");
}

/// A request's class is its operation's in the catalog, a literal segment before a template's: `/things/draft` is not
/// `/things/{id}`. A service's operation the catalog does not hold is a read as a GET, else held.
#[tokio::test]
async fn the_gate_classes_a_request_by_its_operation_literal_first() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let document = json!({
		"openapi": "3.1.0",
		"info": { "title": "playbook", "version": "1" },
		"servers": [{ "url": "/" }],
		"paths": {
			"/things/{id}": { "post": { "operationId": "send_thing", "x-outward": true, "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }] } },
			"/things/draft": { "post": { "operationId": "draft_thing" } },
		},
		"components": { "schemas": {} },
	});
	let routes = Router::new()
		.route("/openapi.json", axum::routing::get(move || std::future::ready(axum::Json(document.clone()))))
		.route("/things/{id}", axum::routing::post(|| async { "done" }));
	let (base, _) = testing::upstream(routes).await;
	let (sign_in, forward) = testing::conductor(panel.clone(), operator(), "dev@localhost", &base.parse().unwrap());
	forward.catalog().follow(testing::services(&base.parse().unwrap()), tokio::sync::watch::channel(true).1).await;
	let app = sa_server::http::app(sign_in, Some(forward), None, sa_server::http::Limits::default(), None, None, None, testing::sandbox(), None);
	let mut user = Browser::default();
	user.sign_in(&app).await;
	let (_, made) = user.call(&app, Method::POST, "/api/v1/me/keys", Some(json!({ "name": "crm", "approval": "spend" }))).await;
	let key = made["key"].as_str().unwrap().to_owned();

	let (status, body) = keyed(&app, &key, Method::POST, "/api/playbook/things/draft", None, &[]).await;
	assert_eq!(status, StatusCode::OK, "a write, runs: {body}");
	let (status, body) = keyed(&app, &key, Method::POST, "/api/playbook/things/42", None, &[]).await;
	assert_eq!(status, StatusCode::FORBIDDEN, "sends outside, held below act: {body}");
	assert_eq!(body["code"], "held");
	let (status, _) = keyed(&app, &key, Method::POST, "/api/playbook/things/42", None, &[("x-sa-confirmed", "true")]).await;
	assert_eq!(status, StatusCode::OK);
	let (status, _) = keyed(&app, &key, Method::GET, "/api/playbook/unlisted", None, &[]).await;
	assert_ne!(status, StatusCode::FORBIDDEN, "an unlisted GET passes the gate as a read; the service answers it");
	let (status, body) = keyed(&app, &key, Method::POST, "/api/playbook/unlisted", None, &[]).await;
	assert_eq!(status, StatusCode::FORBIDDEN, "an unlisted write is held: {body}");
}

/// Who a key's person is and may do follows concierge's streams, as a grant does.
#[tokio::test]
async fn a_key_follows_concierge_not_a_session() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (base, _) = testing::upstream(Router::new()).await;
	let app = testing::app(panel.clone(), operator(), &base);
	let mut user = Browser::default();
	user.sign_in(&app).await;
	let (_, made) = user.call(&app, Method::POST, "/api/v1/me/keys", Some(json!({ "name": "script", "approval": "ask" }))).await;
	let key = made["key"].as_str().unwrap().to_owned();
	let me = || keyed(&app, &key, Method::GET, "/api/v1/me", None, &[]);
	let (status, _) = user.send(&app, Method::POST, "/auth/logout", &[], true).await;
	assert_eq!(status, StatusCode::NO_CONTENT);
	assert_eq!(me().await.0, StatusCode::OK, "signing out leaves a key be");

	let user_id = DevIdentity::named("dev@localhost");
	let told = |sequence, change| Lifecycle {
		user_id,
		sequence,
		occurred_at: Timestamp::now(),
		change,
	};
	panel.apply_lifecycle(&[told(1, Change::Suspended)], 1).await.unwrap();
	assert_eq!(me().await.0, StatusCode::FORBIDDEN, "suspended");
	panel.apply_lifecycle(&[told(2, Change::Reinstated)], 2).await.unwrap();
	assert_eq!(me().await.0, StatusCode::OK, "reinstated");
	panel.apply_lifecycle(&[told(3, Change::SessionsRevoked)], 3).await.unwrap();
	assert_eq!(me().await.0, StatusCode::UNAUTHORIZED, "concierge ended every session: the key with them");
}
