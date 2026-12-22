//! The library (docs/ARCHITECTURE.md, Library): a category is versions its owner's head moves
//! over; a release is readable by everyone, for good, and adopted into the adopter's own category; a
//! newer release is shown, never taken but by its adopter; a study is published only on a released
//! version, and loads for anyone over the shared queries cache, its pull charged to whoever pulls.

use axum::http::{Method, StatusCode};
use sa_panel::testing::{admin, operator};
use serde_json::{Value, json};

use super::placed::Conductor;

const ANN: &str = "ann@localhost";
const BOB: &str = "bob@localhost";
const CAROL: &str = "carol@localhost";
const PLUMBER: &str = "/api/v1/categories/gcid:plumber/FR";
/// A Places request a pull's listing spends, in tokens.
const PRICE: i64 = 8;
/// A Places request of clermont's, a point, in µ$: [`PRICE`] at the unshared premium.
const SEARCH: i64 = 9600;
/// What each of them holds, in µ$.
const HELD: i64 = 1_000_000;
const PEOPLE: &[(&str, i64)] = &[(ANN, HELD), (BOB, HELD), (CAROL, HELD)];

impl Conductor {
	/// `who`'s plumber in FR applied as `settings` over its head as read: its head version's id.
	async fn apply(&mut self, who: &str, settings: Value) -> i64 {
		let head = self.plumber(who).await["head"]["id"].as_i64().map_or("none".to_owned(), |h| h.to_string());
		let (status, body) = self.call_as(who, Method::PUT, &format!("{PLUMBER}?head={head}"), settings).await;
		assert_eq!(status, StatusCode::OK, "{body}");
		body["head"]["id"].as_i64().unwrap()
	}

	/// `version` released as a new listing of `who`'s: the listing.
	async fn publish(&mut self, who: &str, version: i64, title: &str) -> Value {
		let (status, body) = self
			.call_as(who, Method::POST, "/api/v1/library", json!({ "version": version, "title": title, "about": "", "notes": "first" }))
			.await;
		assert_eq!(status, StatusCode::CREATED, "{body}");
		body
	}

	/// `who`'s plumber in FR, as `GET /categories` answers it.
	async fn plumber(&mut self, who: &str) -> Value {
		let (_, body) = self.call_as(who, Method::GET, "/api/v1/categories", Value::Null).await;
		body["categories"]
			.as_array()
			.unwrap()
			.iter()
			.find(|c| c["trade"]["id"] == "gcid:plumber")
			.cloned()
			.unwrap_or(Value::Null)
	}

	async fn credits(&mut self, who: &str) -> i64 {
		self.call_as(who, Method::GET, "/api/v1/tokens", Value::Null).await.1["credits"].as_i64().unwrap()
	}
}

/// Plombier's settings, a keyword weighed `w`.
fn settings(w: f64) -> Value {
	json!({
		"keywords": [{ "text": "plombier", "weight": 1.0 }, { "text": "fuite d'eau", "weight": w }],
		"additional": [], "excluded": { "words": [], "types": [] }, "demand": null,
	})
}

fn whys(history: &Value) -> Vec<(String, Value, Value)> {
	history["moves"]
		.as_array()
		.unwrap()
		.iter()
		.map(|m| (m["why"].as_str().unwrap().to_owned(), m["from"].clone(), m["to"].clone()))
		.collect()
}

#[tokio::test]
async fn an_apply_read_against_a_head_since_moved_is_refused() {
	let mut s = Conductor::new(operator(), PRICE, PEOPLE).await;
	let read = s.apply(ANN, settings(0.5)).await;
	let moved = s.apply(ANN, settings(0.7)).await;

	let (status, body) = s.call_as(ANN, Method::PUT, &format!("{PLUMBER}?head={read}"), settings(0.9)).await;
	assert_eq!(status, StatusCode::CONFLICT, "{body}");
	assert_eq!(s.plumber(ANN).await["head"]["id"], moved, "nothing applied over the move");
	assert_eq!(
		s.call_as(ANN, Method::PUT, &format!("{PLUMBER}?head=none"), settings(0.9)).await.0,
		StatusCode::CONFLICT,
		"read as not set up, it is"
	);
	assert_eq!(
		s.call_as(ANN, Method::PUT, PLUMBER, settings(0.9)).await.0,
		StatusCode::BAD_REQUEST,
		"no head read, nothing applied"
	);

	let (status, body) = s.call_as(ANN, Method::PUT, &format!("{PLUMBER}?head={moved}"), settings(0.9)).await;
	assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn an_edit_is_a_new_version_and_a_revert_a_move_back() {
	let mut s = Conductor::new(operator(), PRICE, PEOPLE).await;
	let one = s.apply(ANN, settings(0.5)).await;
	let two = s.apply(ANN, settings(0.7)).await;
	assert_ne!(one, two, "an edit writes a version, never over one");
	assert_eq!(s.apply(ANN, settings(0.7)).await, two, "the head's own settings move nothing");
	let (status, back) = s.call_as(ANN, Method::POST, &format!("{PLUMBER}/head"), json!({ "version": one })).await;
	assert_eq!((status, &back["head"]["id"]), (StatusCode::OK, &json!(one)), "{back}");
	let (_, history) = s.call_as(ANN, Method::GET, &format!("{PLUMBER}/history"), Value::Null).await;
	assert_eq!(
		whys(&history),
		[
			("edit".to_owned(), Value::Null, json!(one)),
			("edit".to_owned(), json!(one), json!(two)),
			("revert".to_owned(), json!(two), json!(one))
		]
	);
	let (status, _) = s.call_as(ANN, Method::POST, &format!("{PLUMBER}/head"), json!({ "version": 999 })).await;
	assert_eq!(status, StatusCode::BAD_REQUEST, "only to one of its own history");
}

#[tokio::test]
async fn a_release_is_adopted_into_the_adopters_own_category_and_updated_only_by_them() {
	let mut s = Conductor::new(operator(), PRICE, PEOPLE).await;
	let one = s.apply(ANN, settings(0.5)).await;
	let listing = s.publish(ANN, one, "Plombier, Clermont").await;
	let id = listing["id"].as_i64().unwrap();
	let (_, browsed) = s.call_as(BOB, Method::GET, "/api/v1/library?country=FR&q=plomb&sort=recent", Value::Null).await;
	assert_eq!(browsed["listings"][0]["id"], json!(id), "{browsed}");
	assert_eq!(browsed["listings"][0]["mine"], json!(false));

	let lv1 = listing["latest"]["id"].clone();
	let (status, adopted) = s.call_as(BOB, Method::POST, &format!("{PLUMBER}/head"), json!({ "version": one, "listing_version": lv1 })).await;
	assert_eq!(status, StatusCode::OK, "{adopted}");
	assert_eq!(
		(&adopted["head"]["id"], &adopted["lineage"]["listing"], &adopted["lineage"]["edited"]),
		(&json!(one), &json!(id), &json!(false)),
		"Bob's own category, standing on Ann's version"
	);
	assert_eq!(s.plumber(ANN).await["lineage"], Value::Null, "Ann's is her own");

	let two = s.apply(ANN, settings(0.9)).await;
	let (status, body) = s
		.call_as(
			ANN,
			Method::POST,
			&format!("/api/v1/library/{id}/versions"),
			json!({ "version": two, "notes": "drains weigh more" }),
		)
		.await;
	assert_eq!(status, StatusCode::CREATED, "{body}");
	let bobs = s.plumber(BOB).await;
	assert_eq!((&bobs["head"]["id"], &bobs["lineage"]["upstream"]["n"]), (&json!(one), &json!(2)), "shown, not taken: {bobs}");

	let upstream = bobs["lineage"]["upstream"].clone();
	let (status, updated) = s
		.call_as(
			BOB,
			Method::POST,
			&format!("{PLUMBER}/head"),
			json!({ "version": upstream["version"], "listing_version": upstream["id"] }),
		)
		.await;
	assert_eq!(
		(status, &updated["head"]["id"], &updated["lineage"]["upstream"]),
		(StatusCode::OK, &json!(two), &Value::Null),
		"{updated}"
	);
	let (_, history) = s.call_as(BOB, Method::GET, &format!("{PLUMBER}/history"), Value::Null).await;
	assert_eq!(whys(&history), [("adopt".to_owned(), Value::Null, json!(one)), ("update".to_owned(), json!(one), json!(two))]);
	let (_, detail) = s.call_as(CAROL, Method::GET, &format!("/api/v1/library/{id}"), Value::Null).await;
	assert_eq!(detail["listing"]["used_by"], json!(1), "Bob's lineage is it: {detail}");
}

#[tokio::test]
async fn a_category_where_placement_holds_no_base_is_checked_whole() {
	let mut s = Conductor::new(operator(), PRICE, PEOPLE).await;
	let off = json!({ "keywords": [{ "text": "plumber", "weight": 0.5 }], "additional": [], "excluded": { "words": [], "types": [] }, "demand": null });
	let (status, body) = s.call_as(ANN, Method::PUT, "/api/v1/categories/gcid:plumber/GB?head=none", off).await;
	assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
	assert!(body["error"].as_str().unwrap().contains("trade's name"), "placement's own sentence: {body}");
}

#[tokio::test]
async fn an_unreleased_version_is_its_owners_alone() {
	let mut s = Conductor::new(operator(), PRICE, PEOPLE).await;
	let one = s.apply(ANN, settings(0.5)).await;
	let uri = format!("/api/v1/category-versions/{one}");
	assert_eq!(s.call_as(ANN, Method::GET, &uri, Value::Null).await.0, StatusCode::OK);
	assert_eq!(s.call_as(BOB, Method::GET, &uri, Value::Null).await.0, StatusCode::NOT_FOUND);
	let study = format!("/api/v1/placement/study?area=clermont&version={one}");
	assert_eq!(s.call_as(BOB, Method::GET, &study, Value::Null).await.0, StatusCode::NOT_FOUND, "nor studied by anyone else");
	let (status, _) = s
		.call_as(BOB, Method::POST, "/api/v1/library", json!({ "version": one, "title": "Mine now", "about": "", "notes": "" }))
		.await;
	assert_eq!(status, StatusCode::NOT_FOUND, "published only by one whose moves include it");
	s.publish(ANN, one, "Plombier").await;
	assert_eq!(s.call_as(BOB, Method::GET, &uri, Value::Null).await.0, StatusCode::OK, "released: everyone's to read");
}

#[tokio::test]
async fn curating_the_standard_library_needs_its_permission() {
	for (permissions, want) in [(operator(), StatusCode::FORBIDDEN), (admin(), StatusCode::NO_CONTENT)] {
		let mut s = Conductor::new(permissions, PRICE, PEOPLE).await;
		let one = s.apply(ANN, settings(0.5)).await;
		let id = s.publish(ANN, one, "Plombier").await["id"].clone();
		let (status, _) = s.call_as(BOB, Method::PUT, &format!("/api/v1/library/{id}/standard"), json!({ "rank": 1 })).await;
		assert_eq!(status, want);
		let (_, standard) = s.call_as(BOB, Method::GET, "/api/v1/library?kind=standard&sort=rank", Value::Null).await;
		assert_eq!(standard["listings"].as_array().unwrap().len(), usize::from(want == StatusCode::NO_CONTENT), "{standard}");
	}
}

#[tokio::test]
async fn a_withdrawn_listing_hides_from_strangers_and_stays_with_its_adopters() {
	let mut s = Conductor::new(operator(), PRICE, PEOPLE).await;
	let one = s.apply(ANN, settings(0.5)).await;
	let listing = s.publish(ANN, one, "Plombier").await;
	let id = listing["id"].as_i64().unwrap();
	s.call_as(
		BOB,
		Method::POST,
		&format!("{PLUMBER}/head"),
		json!({ "version": one, "listing_version": listing["latest"]["id"] }),
	)
	.await;
	assert_eq!(
		s.call_as(ANN, Method::POST, &format!("/api/v1/library/{id}/withdraw"), Value::Null).await.0,
		StatusCode::NO_CONTENT
	);

	let (_, browsed) = s.call_as(CAROL, Method::GET, "/api/v1/library?sort=recent", Value::Null).await;
	assert_eq!(browsed["listings"], json!([]), "hidden from browsing");
	assert_eq!(s.call_as(CAROL, Method::GET, &format!("/api/v1/library/{id}"), Value::Null).await.0, StatusCode::NOT_FOUND);
	let (status, _) = s
		.call_as(
			CAROL,
			Method::POST,
			&format!("{PLUMBER}/head"),
			json!({ "version": one, "listing_version": listing["latest"]["id"] }),
		)
		.await;
	assert_eq!(status, StatusCode::NOT_FOUND, "nor adopted by someone new");

	assert_eq!(
		s.call_as(BOB, Method::GET, &format!("/api/v1/library/{id}"), Value::Null).await.0,
		StatusCode::OK,
		"Bob stands on it"
	);
	assert_eq!(s.plumber(BOB).await["lineage"]["withdrawn"], json!(true));
	assert_eq!(
		s.call_as(CAROL, Method::GET, &format!("/api/v1/category-versions/{one}"), Value::Null).await.0,
		StatusCode::OK,
		"released is released"
	);
}

#[tokio::test]
async fn a_study_is_published_only_on_a_released_version_or_releasing_it() {
	let mut s = Conductor::new(operator(), PRICE, PEOPLE).await;
	let one = s.apply(ANN, settings(0.5)).await;
	let publish = |release: Value| json!({ "area": "clermont", "version": one, "title": "Clermont plumbers", "release": release });
	let (status, refused) = s.call_as(ANN, Method::POST, "/api/v1/library/studies", publish(Value::Null)).await;
	assert_eq!((status, &refused["code"]), (StatusCode::UNPROCESSABLE_ENTITY, &json!("unreleased_category")), "{refused}");
	let (_, listings) = s.call_as(ANN, Method::GET, "/api/v1/library?kind=mine&sort=recent", Value::Null).await;
	assert_eq!(listings["listings"], json!([]), "nothing released by the refusal");

	let release = json!({ "as": "new", "title": "Plombier", "about": "", "notes": "", "forked_from": null });
	let (status, study) = s.call_as(ANN, Method::POST, "/api/v1/library/studies", publish(release)).await;
	assert_eq!(status, StatusCode::CREATED, "{study}");
	assert_eq!(study["release"]["version"], json!(one), "released in the same write");
	let (_, listed) = s
		.call_as(BOB, Method::GET, "/api/v1/library/studies?trade=gcid:plumber&country=FR&area=clermont", Value::Null)
		.await;
	assert_eq!(listed["studies"][0]["sha"], study["sha"], "{listed}");
}

#[tokio::test]
async fn a_published_study_loads_for_anyone_and_their_pull_is_theirs() {
	let mut s = Conductor::new(admin(), PRICE, PEOPLE).await; // a pull spends: sa:placement:study:spend
	let one = s.apply(ANN, settings(0.5)).await;
	let release = json!({ "as": "new", "title": "Plombier", "about": "", "notes": "", "forked_from": null });
	let (_, study) = s
		.call_as(
			ANN,
			Method::POST,
			"/api/v1/library/studies",
			json!({ "area": "clermont", "version": one, "title": "Clermont", "release": release }),
		)
		.await;
	let uri = format!("/api/v1/placement/studies/{}", study["sha"].as_str().unwrap());

	let (status, payload) = s.call_as(BOB, Method::GET, &uri, Value::Null).await;
	assert_eq!(status, StatusCode::OK, "{payload}");
	assert_eq!((s.searched(), s.credits(BOB).await), (0, HELD), "a read buys nothing");

	let (status, pulled) = s.call_as(BOB, Method::POST, &format!("{uri}/pull?depth=20&via=places"), Value::Null).await;
	assert_eq!(status, StatusCode::OK, "{pulled}");
	let bought = s.searched();
	assert!(bought > 0, "the sweep was lacking");
	assert_eq!(
		(s.credits(BOB).await, s.credits(ANN).await),
		(HELD - SEARCH * i64::try_from(bought).unwrap(), HELD),
		"charged to whoever pulls"
	);

	let (status, _) = s.call_as(CAROL, Method::GET, &uri, Value::Null).await;
	assert_eq!((status, s.searched()), (StatusCode::OK, bought), "held: bought once, for everyone");
	let (status, _) = s.call_as(CAROL, Method::POST, &format!("{uri}/pull?depth=20&via=places"), Value::Null).await;
	let asked = i64::try_from(s.searched() - bought).unwrap();
	assert_eq!(
		(status, s.credits(CAROL).await, s.credits(BOB).await),
		(StatusCode::OK, HELD - SEARCH * asked, HELD - SEARCH * i64::try_from(bought).unwrap()),
		"a pull asks again, at whoever pulls"
	);
}
