//! Who pays for a Places request: the GBP's gmail's own key, its owner's other gmails' keys, then
//! the shared ones at the admin's price in tokens, refused before buying below it; and a gmail's
//! secrets, which never come back.

use std::{
	collections::HashSet,
	sync::{Arc, Mutex},
};

use axum::{
	Json, Router,
	extract::{Path, State},
	http::{HeaderMap, Method, StatusCode},
	response::{IntoResponse, Response},
	routing::get,
};
use sa_panel::{
	Panel,
	import::Export,
	seal::DataKey,
	testing::{FakeBank, TestDb, admin, operator, panel_on},
};
use sa_places::{Google, Keys};
use sa_server::{
	concierge::{Concierge, DevIdentity},
	forward::Forward,
	http,
	signin::{SignIn, SignInConfig},
	testing::{Browser, ORIGIN},
};
use sa_wire::{
	gbp::Allowance,
	prices::{Item, MapLoad, PlacesRequest, Scope},
};
use serde_json::{Value, json};

const PROCOPE: &str = "ChIJprocopeprocopeproc";
const FLORE: &str = "ChIJfloreflorefloreflo";
const SHARED: &str = "shared-rotation-key";

/// Places, as it answers each key: a spent window, a key it refuses, else the place.
#[derive(Clone, Default)]
struct Stub {
	/// The key of each billed request, in order; probes are not billed.
	billed: Arc<Mutex<Vec<String>>>,
	spent: Arc<Mutex<HashSet<String>>>,
}

async fn details(State(s): State<Stub>, headers: HeaderMap, Path(id): Path<String>) -> Response {
	let key = headers["x-goog-api-key"].to_str().unwrap().to_owned();
	if key.starts_with("bad") {
		let refused = json!({"error": {"code": 400, "status": "INVALID_ARGUMENT", "message": "API key not valid. Please pass a valid API key.",
			"details": [{"reason": "API_KEY_INVALID"}]}});
		return (StatusCode::BAD_REQUEST, Json(refused)).into_response();
	}
	if headers["x-goog-fieldmask"] == "id" {
		return Json(json!({ "id": id })).into_response();
	}
	s.billed.lock().unwrap().push(key.clone());
	if s.spent.lock().unwrap().contains(&key) {
		let reset = jiff::Timestamp::now().as_second() as u64;
		let refusal = json!({"error": {"code": 429, "status": "RESOURCE_EXHAUSTED", "details": [{"reason": "RATE_LIMIT_EXCEEDED", "metadata": {
			"consumer": "projects/1", "window_start_time": reset.to_string(), "quota_limit": "GetPlaceRequestPerDayPerProject", "quota_limit_value": "100"}}]}});
		return (StatusCode::TOO_MANY_REQUESTS, Json(refusal)).into_response();
	}
	Json(
		json!({ "id": id, "displayName": { "text": id }, "formattedAddress": "Paris", "location": { "latitude": 48.85, "longitude": 2.33 },
		"addressComponents": [{ "shortText": "FR", "types": ["country", "political"] }] }),
	)
	.into_response()
}

struct World {
	stub: Stub,
	panel: Panel,
	bank: Arc<FakeBank>,
	app: Router,
	b: Browser,
	db: TestDb,
	/// What reached review_archive's stand-in.
	seen: sa_server::testing::Log,
}

impl World {
	/// Signed in, tokens open (the caller's first credits $0.50), the shared rotation one key.
	async fn new() -> Self {
		Self::holding(operator()).await
	}

	async fn holding(permissions: sa_auth::PermissionSet) -> Self {
		Self::behind(permissions, |_| Router::new()).await
	}

	/// With review_archive's stand-in `archive` behind the forward, given Places' base.
	async fn behind(permissions: sa_auth::PermissionSet, archive: impl FnOnce(&str) -> Router) -> Self {
		let stub = Stub::default();
		let places = Router::new().route("/v1/places/{id}", get(details)).with_state(stub.clone());
		let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
		let base = format!("http://{}/v1/places", listener.local_addr().unwrap());
		tokio::spawn(async move { axum::serve(listener, places).await.unwrap() });
		let (upstream, seen) = sa_server::testing::upstream(archive(&base)).await;

		let db = TestDb::create().await;
		let store = db.store().await;
		let google = Google::try_new(Keys::new(vec![("house".to_owned(), SHARED.to_owned())]), Arc::new(sa_places::InOrder), Arc::new(store.clone()))
			.unwrap()
			.spend(true)
			.at(&base);
		let panel = panel_on(
			store,
			DataKey::from_hex(&DataKey::generate_hex().unwrap()).unwrap(),
			google,
			sa_places::Accounts::new(vec![sa_panel::testing::account("house", Some(SHARED), Some("browser-key"))], sa_panel::testing::slices()),
		);
		let bank = Arc::new(FakeBank::default());
		let panel = panel.with_bank(bank.clone());
		let empty = Export {
			people: vec![],
			gmails: vec![],
			gmbs: vec![],
			ledger: vec![],
			kickbacks: vec![],
		};
		panel.import_review_archive(empty).await.unwrap().unwrap();
		let who = DevIdentity {
			user_id: DevIdentity::named("dev@localhost"),
			permissions,
			email: "dev@localhost".to_owned(),
		};
		let config = SignInConfig {
			panel_origin: ORIGIN.to_owned(),
			concierge_origin: ORIGIN.to_owned(),
		};
		let sign_in = SignIn::new(panel.clone(), Concierge::dev(who), config);
		let services = sa_server::testing::services(&upstream.parse().unwrap());
		let forward = Forward::new(sign_in.clone(), services.clone());
		forward.catalog().follow(services, tokio::sync::watch::channel(true).1).await;
		let app = http::app(sign_in, Some(forward), None, Default::default(), None, None, None, sa_server::testing::sandbox(), None);
		let mut b = Browser::default();
		b.sign_in(&app).await;
		Self {
			stub,
			panel,
			bank,
			app,
			b,
			db,
			seen,
		}
	}

	async fn call(&mut self, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
		self.b.call(&self.app, method, uri, body).await
	}

	async fn gmail(&mut self, gmail: &str) -> i64 {
		let (status, added) = self.call(Method::POST, "/api/v1/gmails", Some(json!({ "gmail": gmail }))).await;
		assert_eq!(status, StatusCode::CREATED, "{added}");
		added["id"].as_i64().unwrap()
	}

	async fn price(&self, details: i64) {
		sa_panel::testing::priced(
			&self.panel,
			&[
				(Item::Places(PlacesRequest::Details), details),
				(Item::Places(PlacesRequest::Search), 2 * details),
				(Item::Places(PlacesRequest::Autocomplete), details),
			],
		)
		.await;
	}

	/// Of the caller's trade, added the first time.
	async fn add_gbp(&mut self, gmail: i64, place: &str) -> (StatusCode, Value) {
		let (_, trades) = self.call(Method::GET, "/api/v1/trades", None).await;
		let trade = match &trades["trades"][0]["id"] {
			Value::Null => self.call(Method::POST, "/api/v1/trades", Some(json!({ "name": "Plumbing" }))).await.1["id"].clone(),
			id => id.clone(),
		};
		self.call(
			Method::POST,
			&format!("/api/v1/gmails/{gmail}/gmbs"),
			Some(json!({ "place_id": place, "state": "verified", "trade": trade })),
		)
		.await
	}

	/// The keys the billed requests went out with since asked last.
	async fn price_map(&self, tokens: i64) {
		sa_panel::testing::priced(&self.panel, &[(Item::Map(MapLoad::Map), tokens)]).await;
	}

	async fn load_map(&mut self) -> (StatusCode, Value) {
		self.call(Method::POST, "/api/v1/map/load", Some(json!({ "account": "house" }))).await
	}

	fn billed(&self) -> Vec<String> {
		std::mem::take(&mut *self.stub.billed.lock().unwrap())
	}

	async fn balance(&mut self) -> i64 {
		let (status, tokens) = self.call(Method::GET, "/api/v1/tokens", None).await;
		assert_eq!(status, StatusCode::OK, "{tokens}");
		tokens["credits"].as_i64().unwrap()
	}
}

#[tokio::test]
async fn the_gmails_key_goes_first_then_the_owners_others_then_the_shared_ones_paid_in_tokens() {
	let mut w = World::new().await;
	w.price(3).await;
	let (a, b) = (w.gmail("a@gmail.com").await, w.gmail("b@gmail.com").await);
	for (gmail, key) in [(a, "own-key-of-a"), (b, "own-key-of-b")] {
		let (status, set) = w.call(Method::PUT, &format!("/api/v1/gmails/{gmail}/maps_key"), Some(json!({ "key": key }))).await;
		assert_eq!(status, StatusCode::OK, "{set}");
	}
	let start = w.balance().await;

	w.stub.spent.lock().unwrap().insert("own-key-of-a".to_owned());
	let (status, gbp) = w.add_gbp(a, PROCOPE).await;
	assert_eq!(status, StatusCode::CREATED, "{gbp}");
	assert_eq!(w.billed(), ["own-key-of-a", "own-key-of-b"], "a's own, spent; then b's, the same owner's");
	assert_eq!(w.balance().await, start, "an own key is free");

	w.stub.spent.lock().unwrap().insert("own-key-of-b".to_owned());
	let (status, gbp) = w.add_gbp(b, FLORE).await;
	assert_eq!(status, StatusCode::CREATED, "{gbp}");
	assert_eq!(w.billed(), ["own-key-of-b", SHARED], "a's sits out from before; b's spent now; then the shared key");
	assert_eq!(w.balance().await, start - 3000, "the shared key at its price");
	let (_, ledger) = w.call(Method::GET, "/api/v1/tokens/ledger?limit=10", None).await;
	let charge = &ledger["entries"][0];
	assert_eq!((charge["delta"].as_i64(), charge["service"].as_str()), (Some(-3000), Some("places")), "{ledger}");
	assert_eq!(charge["label"], format!("Places details · {FLORE}"), "{ledger}");

	let (status, found) = w.call(Method::GET, &format!("/api/v1/gmbs/resolve?place={FLORE}&gmail={a}"), None).await;
	assert_eq!(status, StatusCode::OK, "{found}");
	assert_eq!(w.billed(), Vec::<String>::new(), "kept: Google is not asked again");
	assert_eq!(w.balance().await, start - 3000, "and nothing is charged for it");
}

#[tokio::test]
async fn below_the_price_nothing_is_bought() {
	let mut w = World::new().await;
	let gmail = w.gmail("a@gmail.com").await;
	let balance = w.balance().await;
	w.price(balance.div_euclid(1000) + 1).await;
	let (status, refused) = w.add_gbp(gmail, PROCOPE).await;
	assert_eq!((status, &refused["code"]), (StatusCode::PAYMENT_REQUIRED, &json!("unaffordable")), "{refused}");
	assert!(refused["error"].as_str().unwrap().contains("Maps key"), "the remedy named: {refused}");
	assert_eq!(w.billed(), Vec::<String>::new(), "Google never asked");
	assert_eq!(w.balance().await, balance);

	w.price(balance.div_euclid(1000)).await;
	let (status, gbp) = w.add_gbp(gmail, PROCOPE).await;
	assert_eq!(status, StatusCode::CREATED, "the whole balance is enough: {gbp}");
	assert_eq!(w.balance().await, 0);
}

// r[verify wallet.short]
#[tokio::test]
async fn a_buy_past_the_sa_account_is_refused_as_its_balance_short_and_one_past_the_mandate_is_not() {
	let mut w = World::new().await;
	let gmail = w.gmail("a@gmail.com").await; // their first request: the conductor knows them from it
	let who = DevIdentity::named("dev@localhost");
	let subject = sa_panel::scope::Told::Subject {
		user_id: who,
		auth_subject: "dev".to_owned(),
	};
	w.panel.apply_scope(&[subject], 1).await.unwrap();
	w.panel
		.change_balance(who, sa_panel::tokens::Change::Set { n: 0, note: None }, "admin@localhost", jiff::Timestamp::now())
		.await
		.unwrap()
		.unwrap();
	w.bank.fund("dev", 10_000);
	w.price_map(11).await;
	w.price(11).await;

	let short = (
		StatusCode::PAYMENT_REQUIRED,
		json!({ "code": "sa_balance_short", "error": "The map: it costs $0.011, past your $0.00 of credits and $0.01 on your SA account: move money to it" }),
	);
	assert_eq!(w.load_map().await, short);
	assert_eq!(short.1["code"], sa_panel::replica::SA_BALANCE_SHORT, "as a replica reads it");
	let (status, refused) = w.add_gbp(gmail, PROCOPE).await;
	assert_eq!(
		(status, &refused["code"]),
		(StatusCode::PAYMENT_REQUIRED, &json!("sa_balance_short")),
		"a Places buy too: {refused}"
	);
	assert_eq!(w.billed(), Vec::<String>::new(), "Google never asked");
	let (_, tokens) = w.call(Method::GET, "/api/v1/tokens", None).await;
	assert_eq!(
		(&tokens["wallet"], &tokens["reach"]),
		(&json!({ "state": "linked", "allocated": 10_000, "main": null }), &json!(10_000)),
		"{tokens}"
	);

	w.bank.fund_capped("dev", 1_000_000, 10_000);
	let (status, refused) = w.load_map().await;
	assert_eq!(
		(status, &refused["code"]),
		(StatusCode::PAYMENT_REQUIRED, &json!("unaffordable")),
		"no money moved helps: {refused}"
	);

	w.price_map(10).await;
	let (status, bought) = w.load_map().await;
	assert_eq!(status, StatusCode::OK, "{bought}");
	w.panel.send_debits(jiff::Timestamp::now()).await.unwrap();
	let charged: Vec<_> = w.bank.charged().into_iter().map(|d| d.usd_micros).collect();
	assert_eq!(charged, [10_000], "the one bought");
}

#[tokio::test]
async fn a_map_is_bought_before_it_is_built() {
	let mut w = World::new().await;
	let balance = w.balance().await;
	let (status, free) = w.load_map().await;
	assert_eq!((status, &free["balance"]), (StatusCode::OK, &json!(balance)), "never priced: free, not refused: {free}");

	w.price_map(balance.div_euclid(1000) + 1).await;
	let (status, refused) = w.load_map().await;
	assert_eq!((status, &refused["code"]), (StatusCode::PAYMENT_REQUIRED, &json!("unaffordable")), "{refused}");
	assert_eq!(w.balance().await, balance);

	w.price_map(3).await;
	let (status, bought) = w.load_map().await;
	assert_eq!((status, &bought["balance"]), (StatusCode::OK, &json!(balance - 3000)), "{bought}");
	let (_, ledger) = w.call(Method::GET, "/api/v1/tokens/ledger?limit=1", None).await;
	let charge = &ledger["entries"][0];
	assert_eq!((charge["delta"].as_i64(), charge["service"].as_str()), (Some(-3000), Some("map")), "{ledger}");
}

#[tokio::test]
async fn a_gmails_secrets_are_checked_before_kept_and_never_come_back() {
	let mut w = World::new().await;
	let gmail = w.gmail("a@gmail.com").await;
	let key = "own-key-never-shown-1234";

	let (status, refused) = w.call(Method::PUT, &format!("/api/v1/gmails/{gmail}/maps_key"), Some(json!({ "key": "bad-key-of-a" }))).await;
	assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
	assert!(refused["error"].as_str().unwrap().contains("API key not valid"), "Google's reason: {refused}");
	let imap = json!({ "host": "localhost", "username": "a@gmail.com", "password": "app-password-never-shown" });
	let (status, refused) = w.call(Method::PUT, &format!("/api/v1/gmails/{gmail}/imap"), Some(imap)).await;
	assert_eq!(status, StatusCode::BAD_REQUEST, "only a public host is dialled: {refused}");
	let (_, none) = w.call(Method::GET, &format!("/api/v1/gmails/{gmail}/connections"), None).await;
	assert_eq!((&none["imap"], &none["maps_key"]), (&Value::Null, &Value::Null), "a refusal stores nothing: {none}");

	let (status, set) = w.call(Method::PUT, &format!("/api/v1/gmails/{gmail}/maps_key"), Some(json!({ "key": key }))).await;
	assert_eq!(status, StatusCode::OK, "{set}");
	assert_eq!(set["maps_key"]["last4"], "1234");
	for uri in [
		format!("/api/v1/gmails/{gmail}/connections"),
		"/api/v1/gmails".to_owned(),
		format!("/api/v1/gmails/{gmail}/maps_key/test"),
	] {
		let method = if uri.ends_with("/test") { Method::POST } else { Method::GET };
		let (status, read) = w.call(method, &uri, None).await;
		assert_eq!(status, StatusCode::OK, "{uri}: {read}");
		assert!(!read.to_string().contains(key), "{uri} answers the key: {read}");
	}
	for suffix in ["", "-wal"] {
		let file = std::fs::read(format!("{}{suffix}", w.db.path().display())).unwrap_or_default();
		assert!(!file.windows(key.len()).any(|w| w == key.as_bytes()), "the key in the clear in the database{suffix}");
	}

	let (status, _) = w.call(Method::DELETE, &format!("/api/v1/gmails/{gmail}/maps_key"), None).await;
	assert_eq!(status, StatusCode::NO_CONTENT);
	let (_, gone) = w.call(Method::GET, &format!("/api/v1/gmails/{gmail}/connections"), None).await;
	assert_eq!(gone["maps_key"], Value::Null, "{gone}");
}

#[tokio::test]
async fn every_priced_item_is_the_admins_to_price_and_the_archive_is_told() {
	let mut w = World::holding(admin()).await;
	let (status, read) = w.call(Method::GET, "/api/v1/admin/tokens/prices", None).await;
	assert_eq!(status, StatusCode::OK, "{read}");
	let listed: Vec<_> = read["prices"].as_array().unwrap().iter().map(|p| p["item"].as_str().unwrap().to_owned()).collect();
	assert_eq!(listed, Item::all().map(|i| i.to_string()).collect::<Vec<_>>(), "the catalog, whole and in order");
	let row = |read: &Value, item: &str| read["prices"].as_array().unwrap().iter().find(|p| p["item"] == item).unwrap().clone();
	let of = |read: &Value, item: &str| row(read, item)["price"].clone();
	assert_eq!(
		(of(&read, "places.details"), of(&read, "walk.open"), row(&read, "walk.open")["multiplier"]["multiplier"].clone()),
		(json!(0), json!(7000), json!(1.0)),
		"Places free until priced, a walk as the archive metered it: its price its cost, at ×1"
	);

	let (status, set) = w
		.call(
			Method::PUT,
			"/api/v1/admin/tokens/prices",
			Some(json!({ "multipliers": { "places.details": 1.5, "walk.step": 0 }, "costs": { "places.details": 0.002, "map.map": 0.007 } })),
		)
		.await;
	assert_eq!(status, StatusCode::OK, "{set}");
	assert_eq!(
		(of(&set, "places.details"), of(&set, "walk.step"), of(&set, "walk.open")),
		(json!(3000), json!(0), json!(7000)),
		"$0.002 × 1.5; only those given change"
	);
	let map = row(&set, "map.map");
	assert_eq!(
		(&map["price"], &map["cost"]["usd_micros"]),
		(&json!(7000), &json!(7000)),
		"a cost at the first multiplier, ×1: {map}"
	);
	let me = DevIdentity::named("dev@localhost");
	let balance = w.balance().await;
	let told = w.panel.snapshot(jiff::Timestamp::now()).await.unwrap().unwrap().allowances;
	assert_eq!(told[&me], Allowance::Steps(balance.div_euclid(7000)), "the archive is told steps, at the dearest one's price");

	for refused in [
		json!({ "multipliers": { "walk.fly": 1 }, "costs": {} }),
		json!({ "multipliers": { "walk.open": -1 }, "costs": {} }),
		json!({ "multipliers": {}, "costs": { "map.map": -1 } }),
	] {
		let (status, body) = w.call(Method::PUT, "/api/v1/admin/tokens/prices", Some(refused.clone())).await;
		assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}: {body}");
	}
	let (_, after) = w.call(Method::GET, "/api/v1/admin/tokens/prices", None).await;
	assert_eq!(of(&after, "walk.open"), json!(7000), "a refusal changes nothing");
	let free: serde_json::Map<_, _> = Item::all().filter(|i| i.scope() == Scope::ReviewArchive).map(|i| (i.to_string(), json!(0))).collect();
	let (status, set) = w.call(Method::PUT, "/api/v1/admin/tokens/prices", Some(json!({ "multipliers": free, "costs": {} }))).await;
	assert_eq!(status, StatusCode::OK, "{set}");
	let told = w.panel.snapshot(jiff::Timestamp::now()).await.unwrap().unwrap().allowances;
	assert_eq!(told[&me], Allowance::Unbounded, "every step free");

	let mut op = World::new().await;
	let (status, _) = op.call(Method::GET, "/api/v1/admin/tokens/prices", None).await;
	assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn every_paid_answer_and_map_is_counted_once_on_whose_bill() {
	let mut w = World::holding(admin()).await;
	w.price(0).await;
	let gmail = w.gmail("a@gmail.com").await;
	let (status, gbp) = w.add_gbp(gmail, PROCOPE).await;
	assert_eq!(status, StatusCode::CREATED, "{gbp}");
	let (status, set) = w.call(Method::PUT, &format!("/api/v1/gmails/{gmail}/maps_key"), Some(json!({ "key": "own-key-of-a" }))).await;
	assert_eq!(status, StatusCode::OK, "{set}");
	let (status, gbp) = w.add_gbp(gmail, FLORE).await;
	assert_eq!(status, StatusCode::CREATED, "{gbp}");
	let (status, kept) = w.call(Method::GET, &format!("/api/v1/gmbs/resolve?place={FLORE}&gmail={gmail}"), None).await;
	assert_eq!(status, StatusCode::OK, "{kept}");
	w.price_map(0).await;
	for _ in 0..2 {
		assert_eq!(w.load_map().await.0, StatusCode::OK);
	}

	let now = jiff::Timestamp::now().as_millisecond();
	let (status, usage) = w.call(Method::GET, &format!("/api/v1/admin/usage?from={}&to={}", now - 3_600_000, now + 60_000), None).await;
	assert_eq!(status, StatusCode::OK, "{usage}");
	let units = |item: &str, bill: &str| -> i64 {
		usage["days"]
			.as_array()
			.unwrap()
			.iter()
			.filter(|d| d["item"] == item && d["bill"] == bill)
			.map(|d| d["units"].as_i64().unwrap())
			.sum()
	};
	assert_eq!(units("places.details", "ours"), 1, "the shared key's buy: {usage}");
	assert_eq!(units("places.details", "theirs"), 1, "the gmail's own key, and the kept answer not again: {usage}");
	assert_eq!(units("map.map", "ours"), 2, "{usage}");

	let mut op = World::new().await;
	assert_eq!(
		op.call(Method::GET, &format!("/api/v1/admin/usage?from={}&to={now}", now - 1), None).await.0,
		StatusCode::FORBIDDEN
	);
}

#[tokio::test]
async fn a_use_is_costed_at_the_cost_it_had_when_done() {
	let mut w = World::holding(admin()).await;
	let load = async |w: &mut World| w.load_map().await.0;
	let cost = async |w: &mut World, usd: Value| {
		let (status, set) = w
			.call(
				Method::PUT,
				"/api/v1/admin/tokens/prices",
				Some(json!({ "multipliers": { "map.map": 0 }, "costs": { "map.map": usd } })),
			)
			.await;
		assert_eq!(status, StatusCode::OK, "{set}");
	};
	cost(&mut w, json!(0.007)).await;
	assert_eq!(load(&mut w).await, StatusCode::OK);
	cost(&mut w, json!(0.014)).await;
	assert_eq!(load(&mut w).await, StatusCode::OK);

	let now = jiff::Timestamp::now().as_millisecond();
	let (status, usage) = w.call(Method::GET, &format!("/api/v1/admin/usage?from={}&to={}", now - 3_600_000, now + 60_000), None).await;
	assert_eq!(status, StatusCode::OK, "{usage}");
	let maps: Vec<&Value> = usage["days"].as_array().unwrap().iter().filter(|d| d["item"] == "map.map").collect();
	let sum = |field: &str| maps.iter().map(|d| d[field].as_f64().unwrap_or(0.)).sum::<f64>();
	assert_eq!(sum("units"), 2.);
	assert!((sum("usd") - 0.021).abs() < 1e-9, "the first at $0.007, the second at $0.014, free to the person (×0): {usage}");
	assert_eq!(sum("uncosted"), 0., "{usage}");
}

#[tokio::test]
async fn a_spend_is_its_cost_times_the_multiplier_and_keeps_what_it_cost_us() {
	let mut w = World::holding(admin()).await;
	let (status, set) = w
		.call(
			Method::PUT,
			"/api/v1/admin/tokens/prices",
			Some(json!({ "multipliers": { "map.map": 2.5 }, "costs": { "map.map": 0.000007 } })),
		)
		.await;
	assert_eq!(status, StatusCode::OK, "{set}");
	let (_, before) = w.call(Method::GET, "/api/v1/tokens", None).await;
	assert_eq!(
		(&before["prices"]["map.map"], &before["token_usd_micros"]),
		(&json!(18), &json!(1000)),
		"17.5 µ$, rounded up: {before}"
	);
	assert_eq!(w.load_map().await.0, StatusCode::OK);
	let (_, after) = w.call(Method::GET, "/api/v1/tokens", None).await;
	assert_eq!(before["credits"].as_i64().unwrap() - after["credits"].as_i64().unwrap(), 18);

	let now = jiff::Timestamp::now().as_millisecond();
	let (status, flows) = w
		.call(Method::GET, &format!("/api/v1/admin/tokens/flows?from={}&to={}", now - 3_600_000, now + 60_000), None)
		.await;
	assert_eq!(status, StatusCode::OK, "{flows}");
	let spent: Vec<_> = flows["flows"]
		.as_array()
		.unwrap()
		.iter()
		.filter(|f| f["kind"] == "spend")
		.map(|f| (f["usd_micros"].clone(), f["at_cost"].clone()))
		.collect();
	assert_eq!(spent, [(json!(-18), json!(-7))], "charged, and at cost: {flows}");
}

/// review_archive as the conductor's forward sees it: a relink that buys one Places details on
/// the key it is handed, and states so; and a write that buys nothing.
fn archive(places: &str) -> Router {
	let document = json!({
		"openapi": "3.1.0",
		"info": { "title": "review_archive", "version": "1" },
		"servers": [{ "url": "/" }],
		"paths": {
			"/me/gmbs/{gmb}/tracks/{target}/relink": { "post": { "operationId": "relink_track", "x-spends": ["places.details"], "x-quote": { "places.details": 1 } } },
			"/me/settings": { "patch": { "operationId": "patch_my_settings" } },
		},
		"components": { "schemas": {} },
	});
	let places = places.to_owned();
	Router::new().route("/openapi.json", get(move || std::future::ready(Json(document.clone())))).route(
		"/me/gmbs/{gmb}/tracks/{target}/relink",
		axum::routing::post(move |headers: HeaderMap| async move {
			let key = headers[sa_wire::prices::KEY_HEADER].to_str().unwrap().to_owned();
			let asked = reqwest::Client::new()
				.get(format!("{places}/{FLORE}"))
				.header("x-goog-api-key", &key)
				.header("x-goog-fieldmask", "id,displayName,formattedAddress,location,addressComponents")
				.send()
				.await
				.unwrap();
			let status = asked.status();
			let body = asked.text().await.unwrap();
			if status.is_success() {
				let spent = [(sa_wire::prices::SPENT_HEADER, r#"{"places.details":1}"#)];
				return (spent, Json(json!({ "place_id": FLORE }))).into_response();
			}
			let refused = sa_wire::prices::KeyRefused {
				code: sa_wire::prices::KEY_REFUSED.to_owned(),
				error: "Places refused the key".to_owned(),
				status: status.as_u16(),
				body,
			};
			([(sa_wire::prices::SPENT_HEADER, "{}")], (StatusCode::BAD_GATEWAY, Json(refused))).into_response()
		}),
	)
}

#[tokio::test]
async fn review_archive_is_handed_the_key_its_caller_pays_with_their_gbps_gmail_first() {
	let mut w = World::behind(operator(), archive).await;
	w.price(3).await;
	let (a, _b) = (w.gmail("a@gmail.com").await, w.gmail("b@gmail.com").await);
	let (status, set) = w.call(Method::PUT, &format!("/api/v1/gmails/{a}/maps_key"), Some(json!({ "key": "own-key-of-a" }))).await;
	assert_eq!(status, StatusCode::OK, "{set}");
	let (status, gbp) = w.add_gbp(a, PROCOPE).await;
	assert_eq!(status, StatusCode::CREATED, "{gbp}");
	let relink = format!("/api/review_archive/me/gmbs/{}/tracks/1/relink", gbp["id"]);
	w.billed();
	let start = w.balance().await;

	let (status, got) = w.call(Method::POST, &relink, None).await;
	assert_eq!((status, &got["place_id"]), (StatusCode::OK, &json!(FLORE)), "{got}");
	assert_eq!(w.billed(), ["own-key-of-a"], "the GBP's gmail's own key");
	assert_eq!(w.balance().await, start, "free");

	w.stub.spent.lock().unwrap().insert("own-key-of-a".to_owned());
	let (status, _) = w.call(Method::POST, &relink, None).await;
	assert_eq!(status, StatusCode::OK);
	assert_eq!(w.billed(), ["own-key-of-a", SHARED], "theirs spent: the call made again on the rotation's");
	assert_eq!(w.balance().await, start - 3000, "at the price, in their credits");
	let (_, ledger) = w.call(Method::GET, "/api/v1/tokens/ledger?limit=1", None).await;
	assert_eq!(ledger["entries"][0]["label"], "review_archive · Places 1 × Lookup (details)", "{ledger}");

	w.price(start.div_euclid(1000)).await;
	w.seen.lock().unwrap().clear();
	let (status, refused) = w.call(Method::POST, &relink, None).await;
	assert_eq!(status, StatusCode::PAYMENT_REQUIRED, "{refused}");
	assert!(w.seen.lock().unwrap().is_empty(), "refused before the archive is called");
	assert_eq!(w.billed(), Vec::<String>::new(), "Google never asked");
	assert_eq!(w.balance().await, start - 3000);
}

#[tokio::test]
async fn no_key_reaches_a_service_but_one_the_conductor_hands() {
	let mut w = World::behind(operator(), archive).await;
	w.seen.lock().unwrap().clear();
	let (status, _) =
		w.b.send(
			&w.app,
			Method::PATCH,
			"/api/review_archive/me/settings",
			&[(sa_wire::prices::KEY_HEADER, "a-key-of-the-callers")],
			true,
		)
		.await;
	assert_eq!(status, StatusCode::OK);
	let seen = w.seen.lock().unwrap().pop().unwrap();
	assert!(
		seen.headers.get(sa_wire::prices::KEY_HEADER).is_none(),
		"an operation that buys nothing is handed nothing, and a caller's own never passes"
	);
}
