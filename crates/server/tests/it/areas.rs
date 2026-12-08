//! An area carries the country Places says it lies in: a city's from its locality, a point's from
//! a reverse geocode of its centre; a centre at sea is refused. A city's circle is its people's, out
//! of placement's grid.

use std::sync::Arc;

use axum::{
	Json, Router,
	body::Body,
	extract::Path,
	http::{Method, StatusCode},
	routing::get,
};
use gmaps_scan::testing;
use sa_panel::{
	import::Export,
	seal::DataKey,
	testing::{TestDb, operator, panel_on},
};
use sa_places::{Google, Keys};
use sa_server::{
	concierge::{Concierge, DevIdentity},
	http,
	placement::Placement,
	signin::{SignIn, SignInConfig},
	testing::{Browser, ORIGIN, upstream},
};
use sa_wire::prices::{Item, PlacesRequest};
use serde_json::{Value, json};

/// The locality every place id names: Chamalières, its point one the grid places there.
async fn drawn(placement: Option<Placement>) -> (TestDb, Router, Browser) {
	let locality = |Path(id): Path<String>| async move {
		Json(
			json!({ "id": id, "displayName": { "text": "Chamalières" }, "location": { "latitude": 45.775, "longitude": 3.065 },
			"viewport": { "low": { "latitude": 45.7, "longitude": 4.78 }, "high": { "latitude": 45.8, "longitude": 4.9 } },
			"addressComponents": [{ "shortText": "FR", "types": ["country", "political"] }] }),
		)
	};
	let country = |Path(point): Path<String>| async move {
		match point.starts_with("0.0000") {
			true => Json(json!({})),
			false => Json(json!({ "results": [{ "addressComponents": [{ "shortText": "DE", "types": ["country", "political"] }] }] })),
		}
	};
	let (base, _) = upstream(Router::new().route("/v1/places/geocode/{point}", get(country)).route("/v1/places/{id}", get(locality))).await;

	let db = TestDb::create().await;
	let store = db.store().await;
	let google = Google::try_new(Keys::new(vec![("house".to_owned(), "k".to_owned())]), Arc::new(sa_places::InOrder), Arc::new(store.clone()))
		.unwrap()
		.spend(true)
		.at(format!("{base}/v1/places"));
	let panel = panel_on(
		store,
		DataKey::from_hex(&DataKey::generate_hex().unwrap()).unwrap(),
		google,
		sa_places::Accounts::new(vec![sa_panel::testing::account("house", Some("k"), None)], sa_panel::testing::slices()),
	);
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
	sa_panel::testing::priced(&panel, &[PlacesRequest::Details, PlacesRequest::Geocode].map(|r| (Item::Places(r), 0))).await;
	let who = DevIdentity {
		user_id: DevIdentity::named("dev@localhost"),
		permissions: operator(),
		email: "dev@localhost".to_owned(),
	};
	let config = SignInConfig {
		panel_origin: ORIGIN.to_owned(),
		concierge_origin: ORIGIN.to_owned(),
	};
	let app = http::app(
		SignIn::new(panel, Concierge::dev(who), config),
		None,
		None,
		Default::default(),
		None,
		None,
		None,
		sa_server::testing::sandbox(),
		placement,
	);
	let mut b = Browser::default();
	b.sign_in(&app).await;
	(db, app, b)
}

async fn put(app: &Router, b: &mut Browser, slug: &str, body: Value) -> (StatusCode, Value) {
	let (status, _, bytes) = b
		.send_body(
			app,
			Method::PUT,
			&format!("/api/v1/areas/{slug}"),
			&[("content-type", "application/json")],
			true,
			Body::from(body.to_string()),
		)
		.await;
	(status, serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn an_area_has_the_country_its_place_or_its_centre_lies_in() {
	let (_db, app, mut b) = drawn(None).await;
	let mut put = async |slug: &str, body: Value| put(&app, &mut b, slug, body).await;
	let (status, city) = put(
		"chamalieres-5km",
		json!({ "mode": "point", "name": "Chamalières", "center": { "lat": 45.775, "lng": 3.065 }, "radius_m": 5000, "city": "ChIJchamalieres" }),
	)
	.await;
	assert_eq!((status, &city["country"], &city["mode"]), (StatusCode::OK, &json!("FR"), &json!("point")), "{city}");
	let (status, circle) = put(
		"berlin-5km",
		json!({ "mode": "point", "name": "Berlin", "center": { "lat": 52.52, "lng": 13.4 }, "radius_m": 5000, "city": null }),
	)
	.await;
	assert_eq!((status, &circle["country"]), (StatusCode::OK, &json!("DE")), "{circle}");
	let (status, sea) = put(
		"sea",
		json!({ "mode": "point", "name": "Sea", "center": { "lat": 0.0, "lng": 0.0 }, "radius_m": 5000, "city": null }),
	)
	.await;
	assert_eq!(status, StatusCode::BAD_REQUEST, "{sea}");
	let (status, wide) = put(
		"wide",
		json!({ "mode": "point", "name": "Wide", "center": { "lat": 52.52, "lng": 13.4 }, "radius_m": 50_001, "city": null }),
	)
	.await;
	assert_eq!(status, StatusCode::BAD_REQUEST, "past what a point's study frames: {wide}");
	let (status, core) = put("chamalieres", json!({ "mode": "core", "name": "Chamalières · core", "city": "ChIJchamalieres" })).await;
	assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "a city is framed by placement's grid: {core}");
}

/// A city's circle is shown before it is saved, and saved as shown; its two covers frame two.
#[tokio::test]
async fn a_city_area_is_framed_by_its_people() {
	let dir = tempfile::tempdir().unwrap();
	testing::fixture(dir.path()).unwrap();
	let (_db, app, mut b) = drawn(Some(Placement::new(dir.path().to_owned(), gmaps_scan_seo::Seo::try_from(gmaps_scan_seo::Config { maps_pack: None, dataforseo: None, browser: None }).unwrap(), Some("no Maps pack source in this test".to_owned())))).await;
	let mut frame = async |slug: &str, cover: &str| {
		let (status, _, bytes) = b
			.send_body(
				&app,
				Method::GET,
				&format!("/api/v1/areas/{slug}/frame?city=ChIJchamalieres&cover={cover}"),
				&[],
				false,
				Body::empty(),
			)
			.await;
		let frame = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
		assert_eq!(status, StatusCode::OK, "{frame}");
		frame
	};
	let (core, hull) = (frame("chamalieres-core", "core").await, frame("chamalieres-hull", "hull").await);
	assert_eq!((&core["place"], &hull["place"]), (&json!(testing::CHAMALIERES), &json!(testing::CHAMALIERES)));
	assert_ne!(core["radius_m"], hull["radius_m"], "{core} {hull}");

	let (status, area) = put(
		&app,
		&mut b,
		"chamalieres-core",
		json!({ "mode": "core", "name": "Chamalières · core", "city": "ChIJchamalieres" }),
	)
	.await;
	assert_eq!(status, StatusCode::OK, "{area}");
	assert_eq!(
		(&area["mode"], &area["place"], &area["country"], &area["center"], &area["radius_m"]),
		(&json!("core"), &core["place"], &json!("FR"), &core["center"], &core["radius_m"])
	);
}
