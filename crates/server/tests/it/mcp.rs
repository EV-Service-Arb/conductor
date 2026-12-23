//! An MCP client end to end: registered, authorized with PKCE behind a dev sign-in session, its
//! bearer at `/mcp` and the `/api/v1` gate.

use axum::{
	Router,
	body::Body,
	http::{Method, StatusCode, header},
};
use sa_auth::{Principal, Service};
use sa_panel::{
	import::Export,
	testing::{TestDb, operator, panel},
};
use sa_server::testing::{self, Browser, Granted, Mcp, ORIGIN, mcp_grant, mcp_refresh};
use serde_json::{Value, json};

#[tokio::test]
async fn a_client_signs_in_and_acts_as_its_user() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (base, upstream) = testing::upstream(Router::new()).await;
	let app = testing::app(panel.clone(), operator(), &base);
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

	let Granted {
		access: bearer, mut user, session, ..
	} = mcp_grant(&app, "ask").await;

	let (init, client) = Mcp::initialize(&app, &bearer, json!({})).await;
	assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
	let (_, listed) = client.rpc(&app, "tools/list", json!({})).await;
	let names: Vec<&str> = listed["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
	assert_eq!(names, ["search", "read", "write", "spend", "delete", "send", "execute", "poll"]);

	let (found, _) = client.tool(&app, "search", json!({ "query": "move a GBP" })).await;
	assert!(found["operations"].as_array().unwrap().iter().any(|o| o["id"] == "move_gmb"), "{found}");

	let (me, error) = client.tool(&app, "read", json!({ "operation": "me" })).await;
	assert!(!error, "{me}");
	assert_eq!(me["body"]["email"], "dev@localhost");

	let (added, error) = client.tool(&app, "write", json!({ "operation": "apply_category", "path": { "trade": "gcid:plumber", "country": "FR" }, "query": { "head": "none" }, "body": { "keywords": [{ "text": "plombier", "weight": 1.0 }], "additional": [], "excluded": { "words": [], "types": [] }, "demand": null } })).await;
	assert!(!error, "a write with a bearer needs no CSRF: {added}");
	let delete = json!({ "operation": "delete_category", "path": { "trade": "gcid:plumber", "country": "FR" } });
	let (held, error) = client.tool(&app, "delete", delete.clone()).await;
	assert!(error, "{held}");
	assert_eq!(held["body"]["code"], "held", "{held}");
	let id = held["body"]["confirmation"].as_str().expect("the id it is held under").to_owned();
	let (categories, _) = client.tool(&app, "read", json!({ "operation": "categories" })).await;
	assert_eq!(categories["body"]["categories"].as_array().unwrap().len(), 1, "nothing ran: {categories}");
	let (still, error) = client
		.tool(
			&app,
			"delete",
			json!({ "operation": "delete_category", "path": { "trade": "gcid:plumber", "country": "FR" }, "confirmation": id }),
		)
		.await;
	assert!(error, "its person has not run it: {still}");
	assert!(still["body"]["code"] == "held", "its person has not run it: {still}");
	let person: uuid::Uuid = me["body"]["user_id"].as_str().unwrap().parse().unwrap();
	let run = sa_alerts::Call {
		operation: "run_held_call".to_owned(),
		path: [("id".to_owned(), json!(id))].into_iter().collect(),
		body: Value::Null,
	};
	assert_eq!(panel.decide_call(person, person, &run, jiff::Timestamp::now()).await.unwrap(), 201, "run from their alerts");
	let (deleted, error) = client
		.tool(
			&app,
			"delete",
			json!({ "operation": "delete_category", "path": { "trade": "gcid:plumber", "country": "FR" }, "confirmation": id }),
		)
		.await;
	assert!(!error, "{deleted}");
	let (categories, _) = client.tool(&app, "read", json!({ "operation": "categories" })).await;
	assert_eq!(categories["body"]["categories"].as_array().unwrap().len(), 0);

	let gate = |auth: String| {
		let app = app.clone();
		async move { Browser::default().send(&app, Method::GET, "/api/v1/me", &[("authorization", &auth)], false).await.0 }
	};
	assert_eq!(gate(format!("Bearer {bearer}")).await, StatusCode::OK);
	assert_eq!(gate("Bearer nope".to_owned()).await, StatusCode::UNAUTHORIZED);
	assert_eq!(gate(format!("Bearer {session}")).await, StatusCode::UNAUTHORIZED, "a browser's session is no bearer");
	let (status, _) = Mcp {
		bearer: "nope".into(),
		session: client.session.clone(),
	}
	.rpc(&app, "tools/list", json!({}))
	.await;
	assert_eq!(status, StatusCode::UNAUTHORIZED);
	let (status, headers) = Browser::default().send(&app, Method::POST, "/mcp", &[], false).await;
	assert_eq!(status, StatusCode::UNAUTHORIZED);
	assert_eq!(
		headers[header::WWW_AUTHENTICATE],
		format!("Bearer resource_metadata=\"{ORIGIN}/.well-known/oauth-protected-resource/mcp\"").as_str()
	);

	// A service's operation, through the forward: the bearer is the conductor's, never passed up.
	let (status, _) = Browser::default()
		.send(&app, Method::GET, "/api/sites/leads", &[("authorization", &format!("Bearer {bearer}"))], false)
		.await;
	assert_eq!(status, StatusCode::OK);
	let seen = upstream.lock().unwrap().last().cloned().unwrap();
	assert!(!seen.headers.contains_key(header::AUTHORIZATION));
	assert!(matches!(seen.assertion(Service::Sites, None).principal, Principal::User(u) if u.email == "dev@localhost"));

	// The grant is no session: signing out of the panel leaves it be.
	let (status, _) = user.send(&app, Method::POST, "/auth/logout", &[], true).await;
	assert_eq!(status, StatusCode::NO_CONTENT);
	assert_eq!(gate(format!("Bearer {bearer}")).await, StatusCode::OK);
}

/// An operation a service marks its own tool is one on `/mcp`, `<service>_<operation_id>`: its
/// parameters its input, its text answer handed on as it came; the service's description joins the
/// instructions.
#[tokio::test]
async fn a_services_own_tool_is_listed_and_answers_as_it_came() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let document = json!({
		"openapi": "3.1.0",
		"info": { "title": "playbook", "version": "1", "description": "Answers from the service-arb skill." },
		"servers": [{ "url": "/" }],
		"paths": { "/search": { "get": {
			"operationId": "search",
			"summary": "Searches the playbook.",
			"parameters": [{ "name": "q", "in": "query", "required": true, "schema": { "type": "string" } }],
			"x-tool": true,
		} } },
		"components": { "schemas": {} },
	});
	let routes = Router::new()
		.route("/openapi.json", axum::routing::get(move || std::future::ready(axum::Json(document.clone()))))
		.route(
			"/search",
			axum::routing::get(|axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>| async move {
				([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], format!("# Found\n\n\"{}\" is in chapter 3.", q["q"]))
			}),
		);
	let (base, seen) = testing::upstream(routes).await;
	let (sign_in, forward) = testing::conductor(panel.clone(), operator(), "dev@localhost", &base.parse().unwrap());
	forward.catalog().follow(testing::services(&base.parse().unwrap()), tokio::sync::watch::channel(true).1).await;
	let app = sa_server::http::app(
		sign_in,
		Some(forward),
		None,
		sa_server::http::Limits::default(),
		None,
		None,
		None,
		sa_server::testing::sandbox(),
		None,
	);
	let bearer = mcp_grant(&app, "ask").await.access;

	let (init, client) = Mcp::initialize(&app, &bearer, json!({})).await;
	let instructions = init["result"]["instructions"].as_str().unwrap();
	assert!(instructions.starts_with("The Service-Arb panel"), "{instructions}");
	assert!(instructions.contains("Answers from the service-arb skill."), "{instructions}");
	let (_, listed) = client.rpc(&app, "tools/list", json!({})).await;
	let own = listed["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "playbook_search").cloned().unwrap();
	assert_eq!(own["inputSchema"]["required"], json!(["q"]), "{own}");
	assert_eq!(own["annotations"]["readOnlyHint"], true);

	let (status, res) = client.rpc(&app, "tools/call", json!({ "name": "playbook_search", "arguments": { "q": "a GBP's name" } })).await;
	assert_eq!(status, StatusCode::OK);
	assert_eq!(res["result"]["content"][0]["text"], "# Found\n\n\"a GBP's name\" is in chapter 3.", "{res}");
	let asked = seen.lock().unwrap().iter().rev().find(|s| s.path_and_query.starts_with("/search")).cloned().unwrap();
	assert_eq!(asked.path_and_query, "/search?q=a+GBP%27s+name");
	assert!(matches!(asked.assertion(Service::Playbook, None).principal, Principal::User(u) if u.email == "dev@localhost"));
}

/// A grant's level is its scope: granted `spend`, a spending call runs on its own, and one that removes is
/// still held for its person.
#[tokio::test]
async fn a_grant_with_the_spend_scope_spends_on_its_own() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (base, _) = testing::upstream(Router::new()).await;
	let app = testing::app(panel.clone(), operator(), &base);
	let (status, _, body) = Browser::default()
		.send_body(&app, Method::GET, "/.well-known/oauth-protected-resource/mcp", &[], false, Body::empty())
		.await;
	assert_eq!(status, StatusCode::OK);
	assert_eq!(serde_json::from_slice::<Value>(&body).unwrap()["scopes_supported"], json!(["spend", "act"]));
	let bearer = mcp_grant(&app, "spend").await.access;
	let (_, client) = Mcp::initialize(&app, &bearer, json!({})).await;

	let (_, listed) = client.rpc(&app, "tools/list", json!({})).await;
	let spend = listed["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "spend").cloned().unwrap();
	assert!(spend["description"].as_str().unwrap().contains("lets you spend without asking"), "{spend}");
	assert!(spend["inputSchema"]["properties"].get("confirmation").is_none(), "{spend}");
	let (spent, _) = client.tool(&app, "spend", json!({ "operation": "buy_map", "body": { "account": "nope" } })).await;
	assert!(spent.get("proposed").is_none(), "ran: {spent}");
	assert!(spent.get("status").is_some(), "ran: {spent}");
	let (removed, _) = client
		.tool(&app, "delete", json!({ "operation": "delete_category", "path": { "trade": "gcid:plumber", "country": "FR" } }))
		.await;
	assert_eq!(removed["body"]["code"], "held", "{removed}");
}

/// `initialize` opens a session every later request names; one it does not know is 404, so the client
/// initializes anew, and the client's DELETE ends it.
#[tokio::test]
async fn a_client_works_in_the_session_it_opened() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (base, _) = testing::upstream(Router::new()).await;
	let app = testing::app(panel.clone(), operator(), &base);
	let bearer = mcp_grant(&app, "ask").await.access;
	let (_, client) = Mcp::initialize(&app, &bearer, json!({})).await;
	assert_eq!(client.rpc(&app, "ping", json!({})).await.0, StatusCode::OK);
	let auth = format!("Bearer {bearer}");
	let ping = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string();
	let headers = [("authorization", auth.as_str()), ("content-type", "application/json")];
	let (status, ..) = Browser::default().send_body(&app, Method::POST, "/mcp", &headers, false, Body::from(ping.clone())).await;
	assert_eq!(status, StatusCode::BAD_REQUEST, "no session named");
	let (_, other) = Mcp::initialize(&app, &bearer, json!({})).await;
	assert_ne!(other.session, client.session);
	let (status, ..) = Browser::default()
		.send_body(
			&app,
			Method::DELETE,
			"/mcp",
			&[("authorization", &auth), ("mcp-session-id", &client.session)],
			false,
			Body::empty(),
		)
		.await;
	assert_eq!(status, StatusCode::NO_CONTENT);
	assert_eq!(client.rpc(&app, "ping", json!({})).await.0, StatusCode::NOT_FOUND, "ended: initialize anew");
	assert_eq!(other.rpc(&app, "ping", json!({})).await.0, StatusCode::OK);
}

/// A client that declared `elicitation` asks its user what the grant holds: the call waits on the
/// answer's stream for them, runs when they accept, and not when they decline; a `confirmation` is
/// nobody's word there.
#[tokio::test]
async fn a_client_that_elicits_asks_its_user_before_what_the_grant_holds() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (base, _) = testing::upstream(Router::new()).await;
	let app = testing::app(panel.clone(), operator(), &base);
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
	let bearer = mcp_grant(&app, "ask").await.access;
	let (_, client) = Mcp::initialize(&app, &bearer, json!({ "elicitation": {} })).await;
	let (_, listed) = client.rpc(&app, "tools/list", json!({})).await;
	let delete = listed["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "delete").cloned().unwrap();
	assert!(delete["inputSchema"]["properties"].get("confirmation").is_none(), "{delete}");
	let (_, refused) = client
		.rpc(
			&app,
			"tools/call",
			json!({ "name": "read", "arguments": { "operation": "categories", "confirmation": uuid::Uuid::nil() } }),
		)
		.await;
	assert!(refused["error"]["message"].as_str().unwrap().contains("asks its user itself"), "{refused}");

	let (applied, _) = client.tool(&app, "write", json!({ "operation": "apply_category", "path": { "trade": "gcid:plumber", "country": "FR" }, "query": { "head": "none" }, "body": { "keywords": [{ "text": "plombier", "weight": 1.0 }], "additional": [], "excluded": { "words": [], "types": [] }, "demand": null } })).await;
	assert_eq!(applied["status"], 200, "{applied}");
	let mut events = client
		.tool_streamed(&app, "delete", json!({ "operation": "delete_category", "path": { "trade": "gcid:plumber", "country": "FR" } }))
		.await;
	let asked = events.next().await.unwrap();
	assert_eq!(asked["method"], "elicitation/create", "{asked}");
	assert_eq!(asked["params"]["requestedSchema"]["properties"]["approve"]["type"], "boolean");
	assert!(asked["params"]["message"].as_str().unwrap().contains("DELETE"), "{asked}");
	let (categories, _) = client.tool(&app, "read", json!({ "operation": "categories" })).await;
	assert_eq!(categories["body"]["categories"].as_array().unwrap().len(), 1, "nothing ran while it waits");
	assert_eq!(client.answer(&app, &asked["id"], json!({ "action": "decline" })).await, StatusCode::ACCEPTED);
	let (declined, _) = testing::tool_result(&events.next().await.unwrap());
	assert!(declined["declined"].is_string(), "{declined}");
	assert!(events.next().await.is_none());

	let mut events = client
		.tool_streamed(&app, "delete", json!({ "operation": "delete_category", "path": { "trade": "gcid:plumber", "country": "FR" } }))
		.await;
	let asked = events.next().await.unwrap();
	assert_eq!(
		client.answer(&app, &asked["id"], json!({ "action": "accept", "content": { "approve": true } })).await,
		StatusCode::ACCEPTED
	);
	let (deleted, error) = testing::tool_result(&events.next().await.unwrap());
	assert!(!error, "{deleted}");
	assert!(deleted["status"] == 204, "{deleted}");
	let (categories, _) = client.tool(&app, "read", json!({ "operation": "categories" })).await;
	assert_eq!(categories["body"]["categories"].as_array().unwrap().len(), 0);
}

/// What the directory asks of every tool: a title, and annotations that hold for every call of it,
/// because a tool runs only the operations of its class.
#[tokio::test]
async fn every_tool_is_titled_and_runs_only_its_class() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (base, _) = testing::upstream(Router::new()).await;
	let app = testing::app(panel.clone(), operator(), &base);
	let bearer = mcp_grant(&app, "ask").await.access;
	let (_, client) = Mcp::initialize(&app, &bearer, json!({})).await;
	let (_, listed) = client.rpc(&app, "tools/list", json!({})).await;
	let tools = listed["result"]["tools"].as_array().unwrap();
	for t in tools {
		assert!(t["title"].as_str().is_some_and(|s| !s.is_empty()), "{t}");
		let a = &t["annotations"];
		assert!(a["readOnlyHint"].is_boolean(), "{t}");
		assert!(a["destructiveHint"].is_boolean(), "{t}");
		assert!(a["openWorldHint"].is_boolean(), "{t}");
		assert_ne!(a["readOnlyHint"], a["destructiveHint"], "a tool reads or may change: {t}");
	}
	let tool = |name: &str| tools.iter().find(|t| t["name"] == name).unwrap()["annotations"].clone();
	assert_eq!(tool("read")["readOnlyHint"], true);
	assert_eq!(tool("search")["readOnlyHint"], true);
	assert_eq!(tool("execute")["destructiveHint"], true, "a cell may run what deletes");
	for (name, open) in [("write", false), ("spend", true), ("delete", false), ("send", true)] {
		assert_eq!(tool(name)["destructiveHint"], true, "{name}");
		assert_eq!(tool(name)["openWorldHint"], open, "{name}");
	}

	let (found, _) = client.tool(&app, "search", json!({ "query": "resolve a pasted place" })).await;
	let resolve = found["operations"].as_array().unwrap().iter().find(|o| o["id"] == "resolve_place").cloned().unwrap();
	assert_eq!(resolve["method"], "GET");
	assert_eq!(resolve["tool"], "spend", "a GET that buys is no read: {resolve}");
	let (refused, error) = client
		.tool(&app, "read", json!({ "operation": "delete_category", "path": { "trade": "gcid:plumber", "country": "FR" } }))
		.await;
	assert!(error);
	assert!(refused["error"].as_str().unwrap().contains("`delete`"), "names the tool that runs it: {refused}");
	let (refused, error) = client.tool(&app, "read", json!({ "operation": "resolve_place", "query": { "q": "x" } })).await;
	assert!(error, "{refused}");
}

/// MCP's transport: a request a page of another origin sends is refused; Claude's and ChatGPT's own
/// pages and clients that send no `Origin` are not.
#[tokio::test]
async fn a_page_of_another_origin_is_refused() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (base, _) = testing::upstream(Router::new()).await;
	let app = testing::app(panel.clone(), operator(), &base);
	let bearer = mcp_grant(&app, "ask").await.access;
	let auth = format!("Bearer {bearer}");
	let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": { "name": "t", "version": "0" } } })
		.to_string();
	let from = |origin: Option<&'static str>| {
		let (app, auth, init) = (app.clone(), auth.clone(), init.clone());
		async move {
			let mut headers = vec![("authorization", auth.as_str()), ("content-type", "application/json")];
			headers.extend(origin.map(|o| ("origin", o)));
			Browser::default().send_body(&app, Method::POST, "/mcp", &headers, false, Body::from(init)).await.0
		}
	};
	assert_eq!(from(Some("https://evil.example")).await, StatusCode::FORBIDDEN);
	assert_eq!(from(Some("https://claude.ai")).await, StatusCode::OK);
	assert_eq!(from(Some("https://chatgpt.com")).await, StatusCode::OK);
	assert_eq!(from(Some(ORIGIN)).await, StatusCode::OK);
	assert_eq!(from(None).await, StatusCode::OK);
}

/// A grant lives on its refresh tokens: each refresh hands a new pair and spends the token; the same
/// token again within its grace hands the same pair (an answer lost on the way), past it revokes the
/// grant (it was copied).
#[tokio::test]
async fn a_refresh_rotates_and_a_replayed_token_revokes_the_grant() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (base, _) = testing::upstream(Router::new()).await;
	let app = testing::app(panel.clone(), operator(), &base);
	let Granted { access, refresh, client_id, .. } = mcp_grant(&app, "ask").await;
	let me = |token: String| {
		let app = app.clone();
		async move {
			Browser::default()
				.send(&app, Method::GET, "/api/v1/me", &[("authorization", &format!("Bearer {token}"))], false)
				.await
				.0
		}
	};

	let (status, pair) = mcp_refresh(&app, &client_id, &refresh).await;
	assert_eq!(status, StatusCode::OK, "{pair}");
	assert_ne!(pair["refresh_token"], refresh.as_str());
	assert_eq!(me(pair["access_token"].as_str().unwrap().to_owned()).await, StatusCode::OK);
	assert_eq!(me(access.clone()).await, StatusCode::OK, "the old access token lives out its hour");
	let (status, again) = mcp_refresh(&app, &client_id, &refresh).await;
	assert_eq!(status, StatusCode::OK);
	assert_eq!(again["access_token"], pair["access_token"], "within the grace: the same pair");
	let (status, other) = mcp_refresh(&app, "another client", pair["refresh_token"].as_str().unwrap()).await;
	assert_eq!((status, other["error"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_grant")), "a token is its client's");

	let later = jiff::Timestamp::now() + sa_panel::oauth::REFRESH_GRACE + jiff::SignedDuration::from_secs(1);
	assert!(panel.refresh(&client_id, &refresh, later).await.unwrap().is_none(), "presented again past its grace");
	assert_eq!(
		me(pair["access_token"].as_str().unwrap().to_owned()).await,
		StatusCode::UNAUTHORIZED,
		"the grant is revoked, every token with it"
	);
	let (status, refused) = mcp_refresh(&app, &client_id, pair["refresh_token"].as_str().unwrap()).await;
	assert_eq!((status, refused["error"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_grant")));
}

/// A connection is its person's: listed on their account page, its level set or revoked there,
/// and none of it through the connection itself.
#[tokio::test]
async fn a_connection_is_changed_by_its_person_only() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (base, _) = testing::upstream(Router::new()).await;
	let app = testing::app(panel.clone(), operator(), &base);
	let Granted {
		access,
		refresh,
		client_id,
		mut user,
		..
	} = mcp_grant(&app, "ask").await;
	let bearer = format!("Bearer {access}");

	let (status, listed) = user.call(&app, Method::GET, "/api/v1/me/connections", None).await;
	assert_eq!(status, StatusCode::OK, "{listed}");
	let connection = listed["connections"][0].clone();
	assert_eq!(connection["client"], "Claude Code");
	assert_eq!(connection["approval"], "ask");
	let id = connection["id"].as_str().unwrap().to_owned();
	let (status, _) = Browser::default().send(&app, Method::GET, "/api/v1/me/connections", &[("authorization", &bearer)], false).await;
	assert_eq!(status, StatusCode::FORBIDDEN, "a client does not raise its own level");

	let (status, _) = user.call(&app, Method::PUT, &format!("/api/v1/me/connections/{id}"), Some(json!({ "approval": "act" }))).await;
	assert_eq!(status, StatusCode::NO_CONTENT);
	let (_, client) = Mcp::initialize(&app, &access, json!({})).await;
	let (_, listed) = client.rpc(&app, "tools/list", json!({})).await;
	let delete = listed["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "delete").cloned().unwrap();
	assert!(
		delete["description"].as_str().unwrap().contains("lets you act without asking"),
		"the new level, no reconnect: {delete}"
	);

	let (status, _) = user.call(&app, Method::DELETE, &format!("/api/v1/me/connections/{id}"), None).await;
	assert_eq!(status, StatusCode::NO_CONTENT);
	let (status, _) = Browser::default().send(&app, Method::GET, "/api/v1/me", &[("authorization", &bearer)], false).await;
	assert_eq!(status, StatusCode::UNAUTHORIZED);
	let (status, _) = mcp_refresh(&app, &client_id, &refresh).await;
	assert_eq!(status, StatusCode::BAD_REQUEST);
	let (_, listed) = user.call(&app, Method::GET, "/api/v1/me/connections", None).await;
	assert_eq!(listed["connections"], json!([]));
}
