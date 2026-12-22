//! Placement's studies (docs/ARCHITECTURE.md, Placement): the conductor builds a study's Definition
//! from its own areas and the caller's trades, and placement's library builds it over a work dir of
//! real Filosofi rows (`gmaps_scan::testing`); a pull is sold per unit each listing spends of the Via it
//! names (Tokens and GBPs): the library says what the study lacks, the conductor buys it into the queries
//! cache and charges the person for it.

use std::sync::atomic::Ordering;

use axum::{
	body::Body,
	http::{Method, StatusCode},
};
use jiff::Timestamp;
use sa_panel::{
	testing::{TestDb, admin, operator, panel},
	tokens::Change,
};
use sa_server::{concierge::DevIdentity, testing::Browser};
use serde_json::{Value, json};

use super::placed::Conductor;

const PLUMBER: &str = "gcid:plumber";
const EMAIL: &str = "dev-admin@localhost";
const OTHER: &str = "other@localhost";
/// The listings of the sweep over central Clermont: its two terms from each of its lattice's 21 nodes. A page
/// more lies behind the first of them.
const NEED: usize = 42;
/// A Places request of clermont's at price 8, in µ$: a point, its lattice its own, at the unshared premium.
const SEARCH: i64 = 9600;
/// What the caller holds unless a test says otherwise, in µ$.
const HELD: i64 = 1_000_000;
/// Each listing read to two pages: the first page and the one behind it.
const DEPTH: &str = "depth=40";
fn settings(keywords: &[(&str, Option<f64>)], demand: Value) -> Value {
	let keywords: Vec<Value> = keywords.iter().map(|(text, weight)| json!({ "text": text, "weight": weight })).collect();
	json!({ "keywords": keywords, "additional": [], "excluded": { "words": [], "types": [] }, "demand": demand })
}

fn plumbing() -> Value {
	settings(&[("plombier", Some(1.)), ("fuite d'eau", Some(0.5))], Value::Null)
}

#[tokio::test]
async fn a_study_is_built_from_the_conductors_rows() {
	let mut c = Conductor::new(operator(), 8, &[(EMAIL, HELD)]).await;
	let plumbing = c.category(PLUMBER, "FR", plumbing()).await;

	let (status, payload) = c.call(Method::GET, &format!("/api/v1/placement/study?area=clermont&version={plumbing}"), Value::Null).await;
	assert_eq!(status, StatusCode::OK, "{payload}");
	assert_eq!(payload["name"], "Plombier·FR·clermont");
	assert_eq!(payload["notice"]["missing"], NEED, "nothing is held, and a read never buys: {payload}");
	assert_eq!(c.searched(), 0);

	let (status, payload) = c.call(Method::GET, "/api/v1/placement/study?area=clermont", Value::Null).await;
	assert_eq!(status, StatusCode::OK);
	assert_eq!(
		(&payload["name"], &payload["trade"], &payload["notice"]),
		(&json!("clermont"), &Value::Null, &Value::Null),
		"the area's grid alone"
	);
	assert_eq!(c.studied().len(), 2, "both kept where `fit` harvests them");

	let (status, catalog) = c.call(Method::GET, "/api/v1/placement/catalog", Value::Null).await;
	assert_eq!(status, StatusCode::OK);
	assert_eq!(
		(
			&catalog["countries"],
			&catalog["vias"],
			&catalog["depths"],
			&catalog["precisions"],
			&catalog["older"][0],
			&catalog["older"][14]
		),
		(
			&json!(["FR", "US"]),
			&json!(["places", "data_for_seo"]),
			&json!([20, 40, 60, 80, 100]),
			&json!([2, 1, 0, -1, -2]),
			&json!({ "label": "1h", "secs": 3600 }),
			&json!({ "label": "1y", "secs": 365 * 86_400 })
		),
		"{catalog}"
	);
}

#[tokio::test]
async fn a_category_not_to_be_studied_is_refused_by_why() {
	let mut c = Conductor::new(operator(), 8, &[(EMAIL, HELD)]).await;
	let version = c.category(PLUMBER, "US", settings(&[("plumber", Some(1.))], Value::Null)).await;
	let (status, body) = c.call(Method::GET, &format!("/api/v1/placement/study?area=clermont&version={version}"), Value::Null).await;
	assert_eq!((status, &body["code"]), (StatusCode::UNPROCESSABLE_ENTITY, &json!("another_country")), "{body}");
	assert_eq!(
		c.send(Method::GET, "/api/v1/placement/study?area=clermont&version=999999", Value::Null).await.0,
		StatusCode::NOT_FOUND,
		"not a version of the caller's"
	);
	assert_eq!(
		c.send(Method::GET, "/api/v1/placement/study?area=paris", Value::Null).await.0,
		StatusCode::NOT_FOUND,
		"no such area"
	);
	let (status, body) = c.call(Method::GET, "/api/v1/placement/study?area=london", Value::Null).await;
	assert_eq!(
		(status, &body["code"]),
		(StatusCode::UNPROCESSABLE_ENTITY, &json!("unstudied")),
		"placement holds no base for GB: {body}"
	);
	assert!(!c.dir.path().join("studies").exists(), "nothing was studied");
}

#[tokio::test]
async fn a_pull_buys_what_the_study_lacks_and_is_charged_for_it() {
	let mut c = Conductor::new(admin(), 8, &[(EMAIL, HELD)]).await;
	let plumbing = c.category(PLUMBER, "FR", plumbing()).await;
	let study = format!("/api/v1/placement/study?area=clermont&version={plumbing}");
	assert_eq!(c.call(Method::GET, &study, Value::Null).await.1["notice"]["missing"], NEED, "read, and kept");

	let (status, payload) = c
		.call(
			Method::POST,
			&format!("/api/v1/placement/study/pull?area=clermont&version={plumbing}&{DEPTH}&via=places"),
			Value::Null,
		)
		.await;
	assert_eq!(status, StatusCode::OK, "{payload}");
	assert_eq!(payload["notice"], Value::Null, "built of what was bought: {payload}");
	assert_eq!(payload["trade"]["tiers"][0]["name"], "Plombier", "named in the country's language");
	assert_eq!(c.searched(), NEED + 1, "asked again after each round, until none is lacking");
	assert_eq!(c.call(Method::GET, &study, Value::Null).await.1, payload, "the pull's build is the one read since");

	assert_eq!(c.balance().await, HELD - (NEED as i64 + 1) * SEARCH);
	let (_, ledger) = c.call(Method::GET, "/api/v1/tokens/ledger?limit=1", Value::Null).await;
	let charge = &ledger["entries"][0];
	assert_eq!(
		(&charge["delta"], &charge["kind"], &charge["service"], &charge["key"]),
		(&json!(-(NEED as i64 + 1) * SEARCH), &json!("charge"), &json!("listing"), &json!(c.studied()[0])),
		"{charge}"
	);
}

/// A category, applied or staged, files what an area holds without buying or keeping anything: Excluded
/// moves a competitor out of its tier, and what a pull lacks is said before one.
#[tokio::test]
async fn tiers_file_a_staged_category_over_what_is_held() {
	let mut c = Conductor::new(admin(), 8, &[(EMAIL, HELD)]).await;
	let tiers = "/api/v1/placement/tiers?area=clermont&trade=gcid:plumber&country=FR";
	let (status, unpulled) = c.call(Method::POST, tiers, plumbing()).await;
	assert_eq!(status, StatusCode::OK, "{unpulled}");
	assert_eq!(
		(&unpulled["tiers"], &unpulled["excluded"], &unpulled["lacking"]["first"], &unpulled["oldest"]),
		(&json!([{ "name": "Plombier", "competitors": [] }]), &json!([]), &json!(NEED), &Value::Null),
		"a category set up nowhere yet files nothing, and lacks the sweep"
	);

	let version = c.category(PLUMBER, "FR", plumbing()).await;
	let (status, _) = c
		.call(
			Method::POST,
			&format!("/api/v1/placement/study/pull?area=clermont&version={version}&{DEPTH}&via=places"),
			Value::Null,
		)
		.await;
	assert_eq!(status, StatusCode::OK);
	let (searched, kept) = (c.searched(), c.studied());

	let (_, head) = c.call(Method::POST, tiers, plumbing()).await;
	assert_eq!(head["tiers"][0]["competitors"], json!([{ "id": "dupont", "name": "Dupont plombier" }]));
	assert_eq!(head["lacking"]["first"], 0, "{head}");
	assert!(head["oldest"].is_string(), "{head}");

	let mut staged = plumbing();
	staged["excluded"]["words"] = json!(["dupont"]);
	let (_, staged) = c.call(Method::POST, tiers, staged).await;
	assert_eq!(staged["tiers"][0]["competitors"], json!([]));
	assert_eq!(staged["excluded"], json!([{ "id": "dupont", "name": "Dupont plombier", "tier": "Plombier" }]));
	assert_eq!((c.searched(), c.studied()), (searched, kept), "nothing bought, no definition kept");

	let (status, _) = c.call(Method::POST, "/api/v1/placement/tiers?area=london&trade=gcid:plumber&country=FR", plumbing()).await;
	assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "an area of another country");
	let mut unweighed = plumbing();
	unweighed["keywords"] = json!([{ "text": "fuite d'eau", "weight": 1.0 }]);
	let (status, _) = c.call(Method::POST, tiers, unweighed).await;
	assert_eq!(status, StatusCode::BAD_REQUEST, "settings Apply refuses: no trade's name at weight 1");
}

/// Every study of a city stands on the city's one lattice and shares what any of them bought; a
/// point's lattice is its own, and each of its searches is sold at the unshared premium.
#[tokio::test]
async fn a_point_pull_pays_the_unshared_premium_over_a_city_pull() {
	let mut c = Conductor::new(admin(), 10, &[(EMAIL, 10 * HELD)]).await;
	let plumbing = c.category(PLUMBER, "FR", plumbing()).await;
	let mut per_search = Vec::new();
	for area in ["clermont", "chamalieres"] {
		let (searched, balance) = (c.searched(), c.balance().await.as_i64().unwrap());
		let (status, payload) = c
			.call(
				Method::POST,
				&format!("/api/v1/placement/study/pull?area={area}&version={plumbing}&{DEPTH}&via=places"),
				Value::Null,
			)
			.await;
		assert_eq!(status, StatusCode::OK, "{payload}");
		let bought = i64::try_from(c.searched() - searched).unwrap();
		assert!(bought > 0, "{area} bought nothing");
		per_search.push((balance - c.balance().await.as_i64().unwrap()).div_euclid(bought));
	}
	assert_eq!(per_search, [12_000, 10_000], "the point at 1.2 times the city");
}

#[tokio::test]
async fn a_pull_buys_on_its_callers_own_maps_key_first_and_charges_only_the_rotation() {
	let mut c = Conductor::new(admin(), 8, &[(EMAIL, HELD)]).await;
	let (status, gmail) = c.call(Method::POST, "/api/v1/gmails", json!({ "gmail": "a@gmail.com" })).await;
	assert_eq!(status, StatusCode::CREATED, "{gmail}");
	let (status, set) = c.call(Method::PUT, &format!("/api/v1/gmails/{}/maps_key", gmail["id"]), json!({ "key": "own-key-1234" })).await;
	assert_eq!(status, StatusCode::OK, "{set}");
	let plumbing = c.category(PLUMBER, "FR", plumbing()).await;

	let (status, payload) = c
		.call(
			Method::POST,
			&format!("/api/v1/placement/study/pull?area=clermont&version={plumbing}&{DEPTH}&via=places"),
			Value::Null,
		)
		.await;
	assert_eq!(status, StatusCode::OK, "{payload}");
	let keys: Vec<String> = c
		.places
		.lock()
		.unwrap()
		.iter()
		.filter(|s| s.path_and_query.ends_with(":searchText"))
		.map(|s| s.headers["x-goog-api-key"].to_str().unwrap().to_owned())
		.collect();
	assert_eq!(keys, vec!["own-key-1234"; NEED + 1], "every search on the caller's own key");
	assert_eq!(c.balance().await, HELD, "which is free");
}

#[tokio::test]
async fn a_balance_below_the_first_round_buys_nothing_and_is_told_the_need() {
	let mut c = Conductor::new(admin(), 8, &[(EMAIL, 20_000)]).await;
	let plumbing = c.category(PLUMBER, "FR", plumbing()).await;

	let (status, body) = c
		.call(
			Method::POST,
			&format!("/api/v1/placement/study/pull?area=clermont&version={plumbing}&{DEPTH}&via=places"),
			Value::Null,
		)
		.await;
	assert_eq!(
		(status, body),
		(
			StatusCode::PAYMENT_REQUIRED,
			json!({ "code": "unaffordable", "error": "this pull of Google Places: it costs $0.8064, past your $0.02 of credits: let SA charge your wallet" })
		)
	);
	assert_eq!((c.searched(), c.balance().await), (0, json!(20_000)));
}

/// The budget holds at every listing, not only at the first round: past it, a pull ends short of its
/// reach, built and charged for what it bought, none of it owed back; its retry buys only the rest.
#[tokio::test]
async fn a_pull_past_its_budget_ends_short_and_its_retry_buys_only_the_rest() {
	let mut c = Conductor::new(admin(), 8, &[(EMAIL, NEED as i64 * SEARCH)]).await;
	let plumbing = c.category(PLUMBER, "FR", plumbing()).await;
	let uri = format!("/api/v1/placement/study/pull?area=clermont&version={plumbing}&depth=20&precision=1&via=places");

	assert_eq!(c.pull(&uri).await, (StatusCode::OK, Some("4".to_owned())), "the quadrants of the tile cut short, not bought");
	assert_eq!(c.searched(), NEED, "the round's listings, and not the quadrants behind the one cut short");
	let (_, tokens) = c.call(Method::GET, "/api/v1/tokens", Value::Null).await;
	assert_eq!((&tokens["credits"], &tokens["kickbacks"]), (&json!(0), &json!([])), "charged, and owed nothing: {tokens}");
	let study = format!("/api/v1/placement/study?area=clermont&version={plumbing}");
	assert_eq!(c.call(Method::GET, &study, Value::Null).await.1["trade"]["pois"][0]["id"], "dupont", "built of what it bought");

	c.panel
		.change_balance(DevIdentity::named(EMAIL), Change::Set { n: 100_000, note: None }, "admin@localhost", Timestamp::now())
		.await
		.unwrap()
		.unwrap();
	assert_eq!(c.pull(&uri).await, (StatusCode::OK, None));
	assert_eq!(c.searched(), NEED + 4, "what the short pull bought is held");
	assert_eq!(c.balance().await, 100_000 - 4 * SEARCH);

	c.panel
		.change_balance(DevIdentity::named(EMAIL), Change::Set { n: HELD, note: None }, "admin@localhost", Timestamp::now())
		.await
		.unwrap()
		.unwrap();
	assert_eq!(c.pull(&uri).await, (StatusCode::OK, None));
	assert_eq!(c.searched(), NEED + 4, "a pull buys what is lacking, and nothing is");
	assert_eq!(c.pull(&format!("{uri}&older=3600")).await, (StatusCode::OK, None));
	assert_eq!(c.searched(), NEED + 4, "nothing held is an hour old");
	assert_eq!(c.pull(&format!("{uri}&older=0")).await, (StatusCode::OK, None));
	assert_eq!(c.searched(), 2 * NEED + 4, "a refresh of all that is held asks the roots again, none cut short now");
}

/// A pull under way is told to whoever pulls it, tile by tile, and is gone once it ends.
#[tokio::test]
async fn a_pull_under_way_is_told_tile_by_tile_to_its_puller() {
	let mut c = Conductor::new(admin(), 8, &[(EMAIL, HELD), (OTHER, HELD)]).await;
	let plumbing = c.category(PLUMBER, "FR", plumbing()).await;
	let pulling = format!("/api/v1/placement/study/pulling?area=clermont&version={plumbing}");
	assert_eq!(c.call(Method::GET, &pulling, Value::Null).await, (StatusCode::OK, Value::Null), "none under way");

	let pull = format!("/api/v1/placement/study/pull?area=clermont&version={plumbing}&{DEPTH}&via=places");
	let (status, [(_, mine), theirs]) = c.mid_pull(&pull, OTHER, &pulling).await;
	assert_eq!(status, StatusCode::OK);
	let tiles = mine["tiles"].as_array().unwrap_or_else(|| panic!("{mine}"));
	let sum = |k: &str| tiles.iter().map(|t| t[k].as_u64().unwrap()).sum::<u64>();
	assert_eq!((sum("asked"), sum("answered")), (NEED as u64, 0), "its first round, held at its first listing: {mine}");
	assert_eq!(
		(&mine["usd"], &mine["expected"], &mine["listing_usd"]),
		(&json!(0.), &Value::Null, &json!(2. * SEARCH as f64 / 1e6)),
		"a listing at most two Places requests, nothing held to expect more by: {mine}"
	);
	assert_eq!(theirs.0, StatusCode::NOT_FOUND, "a study of a category only its owner reads: {}", theirs.1);
	assert_eq!(c.call(Method::GET, &pulling, Value::Null).await, (StatusCode::OK, Value::Null), "gone once it ends");
}

/// A quote is what a pull at a reach buys, in listings and in each Via's units at its price: this round's,
/// up to every tile at the depth, and once held, what it was answered with. Places reads no further than 60.
#[tokio::test]
async fn a_quote_is_what_a_pull_at_a_reach_buys_in_each_vias_units() {
	let mut c = Conductor::new(admin(), 8, &[(EMAIL, HELD)]).await;
	let plumbing = c.category(PLUMBER, "FR", plumbing()).await;
	let quote = |reach: &str| format!("/api/v1/placement/study/quote?area=clermont&version={plumbing}&{reach}");
	let via = |via: &str, unit: &str, units: Value, refused: Value| json!({ "via": via, "unit": unit, "price": SEARCH, "units": units, "refused": refused });

	let (status, q) = c.call(Method::GET, &quote(DEPTH), Value::Null).await;
	assert_eq!(
		(status, q),
		(
			StatusCode::OK,
			json!({ "first": NEED, "expected": null, "at_most": NEED, "vias": [
				via("places", "Places requests", json!({ "first": 2 * NEED, "expected": null, "at_most": 2 * NEED }), Value::Null),
				via("data_for_seo", "DataForSEO tasks", json!({ "first": NEED, "expected": null, "at_most": NEED }), Value::Null),
			] })
		)
	);
	let (_, q) = c.call(Method::GET, &quote("depth=20&precision=1"), Value::Null).await;
	assert_eq!(q["at_most"], NEED * (1 + 4), "a tile and its quadrants: {q}");
	let (_, q) = c.call(Method::GET, &quote("depth=80"), Value::Null).await;
	assert_eq!(
		(&q["vias"][0]["refused"], &q["vias"][1]["units"]["first"]),
		(&json!("Google Places lists no further than 60 places, and 80 are asked"), &json!(NEED)),
		"{q}"
	);
	assert_eq!(c.send(Method::GET, &quote("depth=30"), Value::Null).await.0, StatusCode::BAD_REQUEST, "a depth is read by 20");
	assert_eq!(c.searched(), 0, "a quote buys nothing");

	assert_eq!(
		c.pull(&format!("/api/v1/placement/study/pull?area=clermont&version={plumbing}&{DEPTH}&via=places")).await,
		(StatusCode::OK, None)
	);
	let (_, q) = c.call(Method::GET, &quote(DEPTH), Value::Null).await;
	assert_eq!(q["first"], 0, "nothing is lacking: {q}");
	let (_, q) = c.call(Method::GET, &quote(&format!("{DEPTH}&older=0")), Value::Null).await;
	assert_eq!(q["expected"], json!(NEED as f64), "a refresh of all that is held asks it again, as it was answered: {q}");
}

/// A study is pulled over DataForSEO as over Places: a task a listing, charged at its price, built the same.
#[tokio::test]
async fn a_pull_over_dataforseo_buys_a_task_a_listing() {
	let mut c = Conductor::new(admin(), 8, &[(EMAIL, HELD)]).await;
	let plumbing = c.category(PLUMBER, "FR", plumbing()).await;
	let (status, payload) = c
		.call(
			Method::POST,
			&format!("/api/v1/placement/study/pull?area=clermont&version={plumbing}&{DEPTH}&via=data_for_seo"),
			Value::Null,
		)
		.await;
	assert_eq!(status, StatusCode::OK, "{payload}");
	assert_eq!(payload["trade"]["pois"][0]["id"], "dupont", "{payload}");
	assert_eq!((c.searched(), c.serped.load(Ordering::SeqCst)), (0, NEED), "a task a listing, and nothing of Places");
	assert_eq!(c.balance().await, HELD - NEED as i64 * SEARCH);
}

/// A Places key spent for its quota ends a pull on the quota's sentence, charged nothing; the same study
/// pulled over DataForSEO then completes, and builds.
#[tokio::test]
async fn a_spent_places_quota_is_said_and_the_pull_completes_over_dataforseo() {
	let mut c = Conductor::new(admin(), 8, &[(EMAIL, HELD)]).await;
	let plumbing = c.category(PLUMBER, "FR", plumbing()).await;
	c.spent.store(true, Ordering::SeqCst);
	let (status, body) = c
		.call(
			Method::POST,
			&format!("/api/v1/placement/study/pull?area=clermont&version={plumbing}&{DEPTH}&via=places"),
			Value::Null,
		)
		.await;
	assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");
	assert!(
		body["error"]
			.as_str()
			.unwrap()
			.contains("Google Places' quota is spent: this key's project is allowed 100 by SearchTextRequestPerDayPerProject"),
		"{body}"
	);
	assert_eq!(c.balance().await, HELD, "a refusal bills nothing");

	let (status, payload) = c
		.call(
			Method::POST,
			&format!("/api/v1/placement/study/pull?area=clermont&version={plumbing}&{DEPTH}&via=data_for_seo"),
			Value::Null,
		)
		.await;
	assert_eq!(status, StatusCode::OK, "{payload}");
	assert_eq!((&payload["notice"], &payload["trade"]["pois"][0]["id"]), (&Value::Null, &json!("dupont")), "{payload}");
}

#[tokio::test]
async fn a_failed_pull_is_charged_what_it_bought_and_owes_it_all_back() {
	let mut c = Conductor::new(admin(), 8, &[(EMAIL, HELD)]).await;
	let unknown = json!({ "expr": "no_such_column", "columns": [], "layers": [] });
	let fails = c.category(PLUMBER, "FR", settings(&[("plombier", Some(1.))], unknown)).await;

	let (status, _) = c
		.send(
			Method::POST,
			&format!("/api/v1/placement/study/pull?area=clermont&version={fails}&{DEPTH}&via=places"),
			Value::Null,
		)
		.await;
	assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "a demand over a column the grid lacks builds nothing");
	let (_, tokens) = c.call(Method::GET, "/api/v1/tokens", Value::Null).await;
	let bought = NEED.div_euclid(2) + 1; // one term from every node, and the page behind the first
	assert_eq!(c.searched(), bought);
	assert_eq!(tokens["credits"], HELD - bought as i64 * SEARCH);
	let owed = &tokens["kickbacks"][0];
	assert_eq!(
		(&owed["amount"], &owed["service"], &owed["key"]),
		(&json!(bought as i64 * SEARCH), &json!("listing"), &json!(c.studied()[0])),
		"{tokens}"
	);
}

#[tokio::test]
async fn a_study_is_filed_under_the_postal_codes_of_its_communes() {
	let mut c = Conductor::new(operator(), 8, &[(EMAIL, 1000)]).await;
	let demand = json!({ "expr": "ind", "columns": [], "layers": [] });
	let plumbing = c.category(PLUMBER, "FR", settings(&[("plombier", Some(1.))], demand)).await;

	let (status, postal) = c
		.call(Method::GET, &format!("/api/v1/placement/study/postal?area=clermont&version={plumbing}"), Value::Null)
		.await;
	assert_eq!(status, StatusCode::OK, "{postal}");
	let codes: Vec<&str> = postal["areas"].as_array().unwrap().iter().map(|a| a["code"].as_str().unwrap()).collect();
	assert_eq!(codes, ["63000", "63100", "63400"]);
	assert!(
		postal["areas"]
			.as_array()
			.unwrap()
			.iter()
			.all(|a| a["demand"].as_f64().unwrap() > 0. && !a["rings"][0].as_array().unwrap().is_empty()),
		"{postal}"
	);
	assert_eq!(c.searched(), 0, "of what is held");

	let (status, alone) = c.call(Method::GET, "/api/v1/placement/study/postal?area=clermont", Value::Null).await;
	assert_eq!(status, StatusCode::OK, "{alone}");
	assert_eq!(alone["areas"][0]["demand"], Value::Null, "the grid alone has no demand");
	let (status, body) = c.call(Method::GET, "/api/v1/placement/study/postal?area=london", Value::Null).await;
	assert_eq!((status, &body["code"]), (StatusCode::UNPROCESSABLE_ENTITY, &json!("unstudied")), "{body}");
}

#[tokio::test]
async fn reading_studies_is_not_pulling_them() {
	let mut c = Conductor::new(operator(), 8, &[(EMAIL, HELD)]).await;
	let plumbing = c.category(PLUMBER, "FR", plumbing()).await;

	let (status, _) = c
		.send(
			Method::POST,
			&format!("/api/v1/placement/study/pull?area=clermont&version={plumbing}&{DEPTH}&via=places"),
			Value::Null,
		)
		.await;
	assert_eq!(status, StatusCode::FORBIDDEN);
	assert_eq!(c.searched(), 0);
}

#[tokio::test]
async fn a_person_reads_the_prices_and_sets_above_what_they_are_asked() {
	let mut c = Conductor::new(admin(), 8, &[(EMAIL, HELD)]).await;

	let (_, tokens) = c.call(Method::GET, "/api/v1/tokens", Value::Null).await;
	assert_eq!(
		(&tokens["prices"]["listing.places"], &tokens["unshared_premium"], &tokens["confirm_above"]),
		(&json!(8000), &json!(1200), &json!(100_000)),
		"{tokens}"
	);

	assert_eq!(
		c.send(Method::PUT, "/api/v1/tokens/settings", json!({ "confirm_above": 250_000 })).await.0,
		StatusCode::NO_CONTENT
	);
	assert_eq!(c.send(Method::PUT, "/api/v1/tokens/settings", json!({ "confirm_above": -1 })).await.0, StatusCode::BAD_REQUEST);
	assert_eq!(c.call(Method::GET, "/api/v1/tokens", Value::Null).await.1["confirm_above"], 250_000);
}

#[tokio::test]
async fn without_placement_its_studies_are_not_connected() {
	let db = TestDb::create().await;
	let (sign_in, _) = sa_server::testing::conductor(panel(&db).await, operator(), EMAIL, &"http://127.0.0.1:9".parse().unwrap());
	let app = sa_server::http::app(sign_in, None, None, Default::default(), None, None, None, sa_server::testing::sandbox(), None);
	let mut b = Browser::default();
	b.sign_in(&app).await;
	let (status, _, body) = b.send_body(&app, Method::GET, "/api/v1/placement/catalog", &[], false, Body::empty()).await;
	assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{}", String::from_utf8_lossy(&body));
	assert_eq!(serde_json::from_slice::<Value>(&body).unwrap()["error"], "placement not connected");
}
