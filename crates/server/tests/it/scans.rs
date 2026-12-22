//! Rank scans: a scan of the caller's GBP is queued; the worker asks each point and each rival it
//! names of its Via once (Places, or DataForSEO, each a stub), or each point's Maps pack or AI answer (of a
//! DataForSEO stub), keeps each cell as it answers and one refused with why, and each buy is charged at its price.

use std::{
	sync::{
		Arc,
		Mutex,
		atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
	},
	time::Duration,
};

use axum::{
	Json, Router,
	extract::Path,
	http::{Method, StatusCode},
	response::IntoResponse,
	routing::{get, post},
};
use gmaps_scan_core::{
	LatLng,
	ai::{Engine, Tracked},
	scan::{Device, Setup, Shape, Source, Target},
};
use jiff::Timestamp;
use sa_panel::{
	Panel,
	gmbs::Existing,
	import::Export,
	seal::DataKey,
	testing::{TestDb, admin, own, panel_on},
	tokens::Change,
};
use sa_places::{Google, Keys};
use sa_server::{
	concierge::DevIdentity,
	model::Model,
	placement::Placement,
	testing::{Browser, upstream},
};
use sa_wire::{
	gbp::{Country, OnGoogle},
	prices::{AnswersAsk, ClaudeTokens, Item, KeywordsAsk, ListingAsk, MapsAsk, PlaceAsk, PlacesRequest},
};
use serde_json::{Value, json};

const EMAIL: &str = "dev-admin@localhost";
const AT: LatLng = LatLng { lat: 45.75, lng: 4.84 };
/// The GBP's place, and its rival's.
const ME: &str = "ChIJmeLyonSevenPlombier01";
const RIVAL: &str = "ChIJrivalLyonPlombier0001";
const RIVAL_2: &str = "ChIJrivalLyonPlombier0002";
const RIVAL_3: &str = "ChIJrivalLyonPlombier0003";
const RIVAL_4: &str = "ChIJrivalLyonPlombier0004";

type Archive = Arc<Mutex<Result<(Value, Value), StatusCode>>>;

struct Scanning {
	db: TestDb,
	_dir: tempfile::TempDir,
	panel: Panel,
	placement: Placement,
	app: Router,
	b: Browser,
	gmb: i64,
	/// Searches Places answered or refused.
	searched: Arc<AtomicUsize>,
	/// SERPs DataForSEO answered or refused.
	serped: Arc<AtomicUsize>,
	/// Places ranks three more rivals above the GBP.
	worse: Arc<AtomicBool>,
	/// The reviews DataForSEO counts of each place in a pack.
	votes: Arc<AtomicU64>,
	/// The review archive's overview and the GBP's board; a status, it answers nothing else.
	archive: Archive,
}
impl Scanning {
	/// Places ranks a rival, then the GBP, at every point; it fails every search of "refused". So does
	/// DataForSEO's Maps SERP, an ad above both; a Maps pack is of it when the conductor attached it
	/// (`maps_pack`), as AI answers are: ChatGPT names the rival then another, citing the GBP's Maps link; AI
	/// Mode cites the rival's site. A Places request costs $0.001, a rival's details $0.003, a SERP $0.002, an
	/// answer $0.004 of the $0.10 held.
	async fn new(maps_pack: bool) -> Self {
		Self::with(maps_pack, None).await
	}

	/// As [`Self::new`], answered by `model`.
	async fn with(maps_pack: bool, model: Option<Model>) -> Self {
		let db = TestDb::create().await;
		let searched = Arc::<AtomicUsize>::default();
		let counted = searched.clone();
		let worse = Arc::<AtomicBool>::default();
		let lower = worse.clone();
		let search = move |Json(body): Json<Value>| async move {
			counted.fetch_add(1, Ordering::SeqCst);
			match body["textQuery"].as_str() {
				Some("refused") => (
					StatusCode::SERVICE_UNAVAILABLE,
					Json(json!({"error": {"code": 503, "message": "The service is currently unavailable.", "status": "UNAVAILABLE"}})),
				)
					.into_response(),
				_ if lower.load(Ordering::SeqCst) => Json(json!({"places": [{"id": RIVAL}, {"id": RIVAL_2}, {"id": RIVAL_3}, {"id": RIVAL_4}, {"id": ME}]})).into_response(),
				_ => Json(json!({"places": [{"id": RIVAL}, {"id": ME}]})).into_response(),
			}
		};
		let details = |Path(id): Path<String>| async move {
			Json(
				json!({ "id": id, "displayName": { "text": id }, "formattedAddress": "Lyon", "location": { "latitude": AT.lat, "longitude": AT.lng },
				"rating": 4.5, "userRatingCount": 12, "addressComponents": [{ "shortText": "FR", "types": ["country"] }] }),
			)
		};
		let serped = Arc::<AtomicUsize>::default();
		let counted = serped.clone();
		let votes = Arc::new(AtomicU64::new(312));
		let counts = votes.clone();
		let serp = move |headers: axum::http::HeaderMap, Json(body): Json<Value>| async move {
			counted.fetch_add(1, Ordering::SeqCst);
			assert_eq!(headers["authorization"], "Basic bG9naW46cGFzc3dvcmQ=", "login:password");
			let votes = counts.load(Ordering::SeqCst);
			let item = |kind: &str, rank: u64, id: &str| json!({"type": kind, "rank_group": rank, "place_id": id, "title": id, "latitude": AT.lat, "longitude": AT.lng, "rating": {"value": 4.8, "votes_count": votes}, "category": "Plumber"});
			let task = match body[0]["keyword"].as_str() {
				// seen live: a request answered with no task, billed nothing
				Some("empty") => return Json(json!({"status_code": 20000, "status_message": "Ok.", "tasks_count": 1, "tasks": []})),
				Some("refused") => json!({"status_code": 40501, "status_message": "Invalid Field: 'keyword'."}),
				_ =>
					json!({"status_code": 20000, "result": [{"items_count": 3, "items": [item("maps_paid_item", 1, "ChIJanAdLyonPlombier00001"), item("maps_search", 1, RIVAL), item("maps_search", 2, ME)]}]}),
			};
			Json(json!({"status_code": 20000, "status_message": "Ok.", "cost": 0.002, "tasks": [task]}))
		};
		let (places, _) = upstream(
			Router::new()
				.route("/v1/places:searchText", post(search))
				.route("/v1/places/{id}", get(details))
				.route("/v3/serp/google/maps/live/advanced", post(serp))
				.route(
					"/v3/ai_optimization/chat_gpt/llm_scraper/live/advanced",
					post(|Json(b): Json<Value>| async move {
						assert_eq!((&b[0]["location_code"], b[0].get("location_coordinate")), (&json!(2250), None), "France's criterion, no point: {b}");
						let maps = format!("https://www.google.com/maps/place/?q=place_id:{ME}");
						Json(json!({"status_code": 20000, "tasks": [{"status_code": 20000, "result": [{
							"markdown": "1. **Rival Plomberie**, rapide. 2. Autre Plombier.",
							"sources": [{"url": maps, "domain": "google.com"}, {"url": "https://pagesjaunes.fr/x", "domain": "pagesjaunes.fr"}],
							"brand_entities": [{"title": "Autre Plombier", "urls": []}],
							"items": [],
						}]}]}))
					}),
				)
				.route(
					"/v3/serp/google/ai_mode/live/advanced",
					post(|Json(b): Json<Value>| async move {
						assert!(b[0]["location_coordinate"].as_str().unwrap().ends_with(",17z"), "a searcher's point, on mobile: {b}");
						assert!(b[0]["device"] == "mobile", "a searcher's point, on mobile: {b}");
						Json(json!({"status_code": 20000, "tasks": [{"status_code": 20000, "result": [{"items": [
							{"type": "ai_overview", "markdown": "Plusieurs plombiers à Lyon.", "references": [{"source": "Rival", "domain": "rival.fr", "url": "https://www.rival.fr/contact", "title": "t", "text": "x"}]},
						]}]}]}))
					}),
				)
				.route(
					"/v3/keywords_data/google_ads/keywords_for_keywords/live",
					post(|Json(b): Json<Value>| async move {
						assert_eq!(
							(&b[0]["location_code"], b[0].get("location_coordinate")),
							(&json!(2250), None),
							"France's criterion, no point: {b}"
						);
						let kw = |k: &str, v: u64| json!({"keyword": k, "search_volume": v, "competition_index": 40});
						Json(json!({"status_code": 20000, "tasks": [{"status_code": 20000, "result": [kw("plombier", 9900), kw("plombier urgence", 1300), kw("fuite d'eau", 2400)]}]}))
					}),
				)
				.route(
					"/v3/keywords_data/google_ads/search_volume/live",
					post(|Json(b): Json<Value>| async move {
						assert_eq!(
							(&b[0]["location_code"], b[0].get("location_coordinate")),
							(&json!(2250), None),
							"France's criterion, no point: {b}"
						);
						Json(json!({"status_code": 20000, "tasks": [{"status_code": 20000, "result": [{"keyword": "plombier", "search_volume": 9900, "competition_index": null}]}]}))
					}),
				),
		)
		.await;
		let google = Google::try_new(Keys::new(vec![("house".to_owned(), "k".to_owned())]), Arc::new(sa_places::InOrder), Arc::new(db.store().await))
			.unwrap()
			.spend(true)
			.at(format!("{places}/v1/places"));
		let panel = panel_on(
			db.store().await,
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
		sa_panel::testing::priced(
			&panel,
			&[
				(Item::Places(PlacesRequest::Details), 0),
				(Item::Listing(ListingAsk::PlacesIds), 1),
				(Item::Place(PlaceAsk::Places), 3),
				(Item::Listing(ListingAsk::DataForSeo), 2),
				(Item::Maps(MapsAsk::Pack), 2),
				(Item::Keywords(KeywordsAsk::Ideas), 5),
				(Item::Keywords(KeywordsAsk::Volumes), 5),
				(Item::Answers(AnswersAsk::ChatGpt), 4),
				(Item::Answers(AnswersAsk::AiMode), 4),
			],
		)
		.await;
		let dir = tempfile::tempdir().unwrap();
		let account = || ["login", "password"].map(str::to_owned);
		let (packs, keywords, answers) = match maps_pack {
			true => {
				let [login, password] = account();
				let account = gmaps_scan_dataforseo::DataForSeo {
					login,
					password,
					origin: places.clone(),
				};
				let packs = gmaps_scan_pack::Packs::try_from(gmaps_scan_pack::Config::DataForSeo(account.clone())).unwrap();
				let keywords = gmaps_scan_keywords::Keywords::try_from(gmaps_scan_keywords::Config::DataForSeo(account.clone())).unwrap();
				let answers = gmaps_scan_ai::Answers::try_from(gmaps_scan_ai::Config::DataForSeo(account)).unwrap();
				(Some(packs), Some(keywords), Some(answers))
			}
			false => (None, None, None),
		};
		let placement = Placement::new(dir.path().to_owned(), sa_server::testing::listings(&places), packs, keywords, answers);
		let archive = Archive::new(Mutex::new(Err(StatusCode::SERVICE_UNAVAILABLE)));
		let (overview, board) = (archive.clone(), archive.clone());
		let (archived, _) = upstream(
			Router::new()
				.route("/me/overview", get(move || async move { overview.lock().unwrap().clone().map(|(o, _)| Json(o)) }))
				.route("/me/gmbs/{gmb}/tracks/{target}/board", get(move || async move { board.lock().unwrap().clone().map(|(_, b)| Json(b)) })),
		)
		.await;
		let (sign_in, forward) = sa_server::testing::conductor(panel.clone(), admin(), EMAIL, &archived.parse().unwrap());
		let app = sa_server::http::app(
			sign_in,
			Some(forward),
			None,
			Default::default(),
			None,
			None,
			model,
			sa_server::testing::sandbox(),
			Some(placement.clone()),
		);
		let mut b = Browser::default();
		b.sign_in(&app).await;
		let mut s = Self {
			db,
			_dir: dir,
			panel: panel.clone(),
			placement,
			app,
			b,
			gmb: 0,
			searched,
			serped,
			worse,
			votes,
			archive,
		};
		s.call(Method::GET, "/api/v1/tokens", Value::Null).await; // the gate records who they are
		let owner = DevIdentity::named(EMAIL);
		let now = Timestamp::now();
		panel
			.change_balance(owner, Change::Set { n: 100_000, note: None }, "admin@localhost", now)
			.await
			.unwrap()
			.unwrap();
		let gmail = panel.add_gmail(owner, "lyon@gmail.com", now).await.unwrap().unwrap().id;
		let e = Existing {
			gmail_id: gmail,
			place: ME.to_owned(),
			state: OnGoogle::Verified,
			name: Some("Lyon 7".to_owned()),
			country: Some(Country::FR),
			trade: None,
		};
		s.gmb = panel.add_gmb(Some(own(owner)), e, now).await.unwrap().unwrap().id;
		s
	}

	async fn call(&mut self, method: Method, path: &str, body: Value) -> (StatusCode, Value) {
		let app = self.app.clone();
		self.b.call(&app, method, path, (!body.is_null()).then_some(body)).await
	}

	/// `setup` of `via` queued, run by the worker until it ends; its read.
	async fn scanned(&mut self, setup: &Setup, via: Option<&str>) -> Value {
		let (status, scan) = self.call(Method::POST, &format!("/api/v1/gmbs/{}/scans", self.gmb), json!({"setup": setup, "via": via})).await;
		assert_eq!(status, StatusCode::CREATED, "{scan}");
		self.run(scan["id"].as_i64().unwrap()).await
	}

	/// Scan `id` run by the worker until it ends; its read.
	async fn run(&mut self, id: i64) -> Value {
		// the worker is dropped once the scan ends, as at a shutdown
		let (_stop, stopped) = tokio::sync::watch::channel(false);
		let worker = sa_server::scans::run(self.panel.clone(), self.placement.clone(), stopped);
		let ended = async {
			for _ in 0..200 {
				let (status, read) = self.call(Method::GET, &format!("/api/v1/scans/{id}"), Value::Null).await;
				assert_eq!(status, StatusCode::OK, "{read}");
				if !["queued", "running"].contains(&read["scan"]["state"].as_str().unwrap()) {
					return read;
				}
				tokio::time::sleep(Duration::from_millis(50)).await;
			}
			panic!("scan {id} never ended");
		};
		tokio::select! {
			() = worker => unreachable!("the worker runs until it is stopped"),
			read = ended => read,
		}
	}

	/// Every schedule's next run due now, as a week on.
	async fn due_now(&self) {
		sqlx::query("UPDATE rank_scan_schedules SET next_at = 0").execute(&self.db.pool().await).await.unwrap();
	}

	async fn balance(&mut self) -> i64 {
		self.call(Method::GET, "/api/v1/tokens", Value::Null).await.1["credits"].as_i64().unwrap()
	}
}

fn setup(terms: &[&str]) -> Setup {
	Setup {
		target: Some(Target {
			place_id: ME.into(),
			name: ME.into(),
			at: AT,
			site: None,
		}),
		terms: terms.iter().map(|t| (*t).to_owned()).collect(),
		language: "fr".into(),
		shape: Shape::Square { side: 3 },
		spacing_m: Some(500),
		center: AT,
		off: vec![8],
		depth: 20,
		source: Source::Listing,
	}
}

/// Each point on is asked once, each rival's details once; every cell is kept, and each buy charged
/// at its price, what the quote said.
#[tokio::test]
async fn a_scan_asks_each_point_and_rival_once_and_charges_each_buy() {
	let mut s = Scanning::new(false).await;
	let (status, quote) = s.call(Method::POST, "/api/v1/scans/quote", json!({"setup": setup(&["plombier"]), "via": "places"})).await;
	assert_eq!(status, StatusCode::OK, "{quote}");
	assert_eq!(
		(quote["searches"]["first"].as_u64(), quote["search"].as_i64(), quote["rival"].as_i64()),
		(Some(8), Some(1000), Some(3000))
	);
	let before = s.balance().await;
	let read = s.scanned(&setup(&["plombier"]), Some("places")).await;
	assert_eq!(read["scan"]["state"], "done", "{read}");
	let cells = read["read"]["cells"][0].as_array().unwrap();
	assert_eq!(cells.iter().filter(|c| c["ids"] == json!([RIVAL, ME])).count(), 8, "{cells:?}");
	assert!(cells[8].is_null(), "the point off is never asked");
	assert_eq!(read["read"]["places"].as_array().unwrap().len(), 2, "both named have their details");
	assert_eq!(
		(read["scan"]["searches"].as_i64(), read["scan"]["rivals"].as_i64(), read["scan"]["spent"].as_i64()),
		(Some(8), Some(2), Some(14_000))
	);
	assert_eq!(s.searched.load(Ordering::SeqCst), 8);
	assert_eq!(before - s.balance().await, 14_000);
}

/// A search Google refuses is its cell's refusal, the scan partial and the rest kept; a resume asks
/// only what it lacks: the refused searches again, nothing it holds.
#[tokio::test]
async fn a_refused_point_is_kept_with_why_and_a_resume_asks_only_it() {
	let mut s = Scanning::new(false).await;
	let read = s.scanned(&setup(&["plombier", "refused"]), Some("places")).await;
	assert_eq!(read["scan"]["state"], "partial", "{read}");
	assert_eq!(read["refused"].as_array().unwrap().len(), 8, "{}", read["refused"]);
	assert!(read["refused"].as_array().unwrap().iter().all(|r| r["term"] == 1 && r["why"].as_str().unwrap().contains("503")));
	assert_eq!(read["read"]["cells"][0].as_array().unwrap().iter().filter(|c| !c.is_null()).count(), 8);
	assert_eq!(read["scan"]["searches"].as_i64(), Some(8), "a refused search is not charged");
	let id = read["scan"]["id"].as_i64().unwrap();
	let asked = s.searched.load(Ordering::SeqCst);
	let (status, _) = s.call(Method::POST, &format!("/api/v1/scans/{id}/resume"), Value::Null).await;
	assert_eq!(status, StatusCode::NO_CONTENT);
	let again = s.run(id).await;
	assert_eq!(again["scan"]["state"], "partial", "{again}");
	assert_eq!(s.searched.load(Ordering::SeqCst) - asked, 8, "only the refused are asked again");
}

/// A GBP not on Google yet is not scanned: it is in no pack.
#[tokio::test]
async fn a_gbp_google_is_verifying_is_not_scanned() {
	let mut s = Scanning::new(false).await;
	let owner = DevIdentity::named(EMAIL);
	let gmail = s.panel.gmails(owner).await.unwrap().0[0].id;
	let e = Existing {
		gmail_id: gmail,
		place: "ChIJpendingLyonPlombier01".to_owned(),
		state: OnGoogle::Verifying,
		name: Some("pending".to_owned()),
		country: Some(Country::FR),
		trade: None,
	};
	let pending = s.panel.add_gmb(Some(own(owner)), e, Timestamp::now()).await.unwrap().unwrap().id;
	let (status, body) = s
		.call(Method::POST, &format!("/api/v1/gmbs/{pending}/scans"), json!({"setup": setup(&["plombier"]), "via": "places"}))
		.await;
	assert_eq!(status, StatusCode::CONFLICT, "{body}");
	assert!(body["error"].as_str().unwrap().contains("until Google verifies it"), "{body}");
}

fn maps(terms: &[&str]) -> Setup {
	Setup {
		source: Source::MapsPack { zoom: 15, device: Device::Mobile },
		..setup(terms)
	}
}

/// A Maps pack scan buys one SERP per point and term, of DataForSEO, and nothing of Places: the SERP
/// names and describes the pack, ads left out. Each is charged at a SERP's price, what the quote said;
/// a SERP refused, or answered with no task, is its cell's refusal, uncharged, asked again on a resume.
#[tokio::test]
async fn a_maps_pack_scan_buys_one_serp_per_cell_and_reads_the_pack() {
	let mut s = Scanning::new(true).await;
	let (_, sources) = s.call(Method::GET, "/api/v1/scans/sources", Value::Null).await;
	assert_eq!(sources, json!({"vias": ["places", "data_for_seo"], "maps_pack": null, "answers": null}));
	let (_, quote) = s.call(Method::POST, "/api/v1/scans/quote", json!({"setup": maps(&["plombier"]), "via": null})).await;
	assert_eq!(
		(quote["searches"]["at_most"].as_u64(), quote["search"].as_i64(), &quote["rival"]),
		(Some(8), Some(2000), &Value::Null),
		"{quote}"
	);
	let before = s.balance().await;
	let read = s.scanned(&maps(&["plombier", "refused", "empty"]), None).await;
	assert_eq!(read["scan"]["state"], "partial", "{read}");
	let why = |t: u64| {
		read["refused"]
			.as_array()
			.unwrap()
			.iter()
			.filter(|r| r["term"] == t)
			.map(|r| r["why"].as_str().unwrap().to_owned())
			.collect::<Vec<_>>()
	};
	assert!(why(2).len() == 8, "{:?}", why(2));
	assert!(why(2).iter().all(|w| w.contains("no task")), "{:?}", why(2));
	assert_eq!(read["read"]["cells"][0].as_array().unwrap().iter().filter(|c| c["ids"] == json!([RIVAL, ME])).count(), 8);
	assert!(why(1).len() == 8, "{:?}", why(1));
	assert!(why(1).iter().all(|w| w.contains("40501")), "{:?}", why(1));
	let names: Vec<&str> = read["read"]["places"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
	assert_eq!(names.len(), 2, "{names:?}");
	assert_eq!((s.serped.load(Ordering::SeqCst), s.searched.load(Ordering::SeqCst)), (24, 0));
	assert_eq!((read["scan"]["searches"].as_i64(), read["scan"]["spent"].as_i64()), (Some(8), Some(16_000)));
	assert_eq!(before - s.balance().await, 16_000);
	let id = read["scan"]["id"].as_i64().unwrap();
	let (status, _) = s.call(Method::POST, &format!("/api/v1/scans/{id}/resume"), Value::Null).await;
	assert_eq!(status, StatusCode::NO_CONTENT);
	s.run(id).await;
	assert_eq!(s.serped.load(Ordering::SeqCst), 40, "a resume asks the refused and the empty again, nothing it holds");
}

/// A scan of a listing over DataForSEO buys one task a point and term: its SERP describes every place it
/// ranks, so no rival is asked of anyone; each task charged at its price, what the quote said.
#[tokio::test]
async fn a_scan_over_dataforseo_buys_a_task_a_cell_and_no_rival() {
	let mut s = Scanning::new(false).await;
	let (_, quote) = s.call(Method::POST, "/api/v1/scans/quote", json!({"setup": setup(&["plombier"]), "via": "data_for_seo"})).await;
	assert_eq!((quote["search"].as_i64(), quote["rival"].as_i64()), (Some(2000), Some(0)), "{quote}");
	let before = s.balance().await;
	let read = s.scanned(&setup(&["plombier"]), Some("data_for_seo")).await;
	assert_eq!(read["scan"]["state"], "done", "{read}");
	assert_eq!(
		read["read"]["cells"][0].as_array().unwrap().iter().filter(|c| c["ids"] == json!([RIVAL, ME])).count(),
		8,
		"the ad left out"
	);
	assert_eq!(read["read"]["places"].as_array().unwrap().len(), 2, "both described by the SERP: {read}");
	assert_eq!((s.serped.load(Ordering::SeqCst), s.searched.load(Ordering::SeqCst)), (8, 0));
	assert_eq!(
		(read["scan"]["searches"].as_i64(), read["scan"]["rivals"].as_i64(), read["scan"]["spent"].as_i64()),
		(Some(8), Some(0), Some(16_000))
	);
	assert_eq!(before - s.balance().await, 16_000);
	let (status, body) = s
		.call(Method::POST, &format!("/api/v1/gmbs/{}/scans", s.gmb), json!({"setup": setup(&["plombier"]), "via": null}))
		.await;
	assert_eq!(status, StatusCode::BAD_REQUEST, "a listing's scan names its Via: {body}");
}

/// Without a DataForSEO account the Maps pack is not scanned, and says why; a listing still is.
#[tokio::test]
async fn the_maps_pack_unconfigured_says_why() {
	let mut s = Scanning::new(false).await;
	let (_, sources) = s.call(Method::GET, "/api/v1/scans/sources", Value::Null).await;
	assert_eq!(sources["vias"], json!(["places", "data_for_seo"]), "{sources}");
	assert!(sources["maps_pack"].as_str().unwrap().contains("no Maps pack source"), "{sources}");
	let (status, body) = s
		.call(Method::POST, &format!("/api/v1/gmbs/{}/scans", s.gmb), json!({"setup": maps(&["plombier"]), "via": null}))
		.await;
	assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
	assert!(body["error"].as_str().unwrap().contains("no Maps pack source"), "{body}");
	assert!(sources["answers"].as_str().unwrap().contains("no AI answers source"), "{sources}");
	let (status, body) = s
		.call(
			Method::POST,
			&format!("/api/v1/gmbs/{}/scans", s.gmb),
			json!({"setup": answers(Engine::AiMode, Shape::Square { side: 3 }), "via": null}),
		)
		.await;
	assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
}

fn answers(engine: Engine, shape: Shape) -> Setup {
	Setup {
		spacing_m: engine.at_point().then_some(500),
		shape,
		off: Vec::new(),
		source: Source::Answers {
			engine,
			rivals: vec![Tracked {
				id: RIVAL.into(),
				name: "Rival Plomberie".into(),
				site: Some("https://rival.fr".into()),
			}],
		},
		..setup(&["plombier"])
	}
}

/// An AI answers scan buys one answer per cell, of DataForSEO: ChatGPT of France from the one point a country
/// engine is asked from (a grid of it refused), AI Mode from each point of a grid. Each cell orders whom its
/// answer names — the rival by name or site, the GBP by its place id in a cited Maps link, a business the
/// engine names as itself — keeps what it cites, and is charged at its engine's price, what the quote said.
/// Actions are not read off it.
#[tokio::test]
async fn an_answers_scan_buys_one_answer_per_cell_and_orders_whom_it_names() {
	let mut s = Scanning::new(true).await;
	let chat = Engine::ChatGpt { country: "FR".into() };
	let (status, body) = s.call(Method::POST, "/api/v1/scans/quote", json!({"setup": answers(chat.clone(), Shape::Square { side: 3 }), "via": null})).await;
	assert!(!status.is_success(), "{status} {body}");
	assert!(body["error"].as_str().unwrap().contains("asked of a country"), "{status} {body}");
	let one = answers(chat, Shape::Rings { rings: 0 });
	let (_, quote) = s.call(Method::POST, "/api/v1/scans/quote", json!({"setup": one, "via": null})).await;
	assert_eq!((quote["searches"]["at_most"].as_u64(), quote["search"].as_i64()), (Some(1), Some(4000)), "{quote}");
	let before = s.balance().await;
	let read = s.scanned(&one, None).await;
	assert_eq!(read["scan"]["state"], "done", "{read}");
	let cell = &read["read"]["cells"][0][0];
	assert_eq!(cell["ids"], json!([RIVAL, "named:Autre Plombier", ME]), "{cell}");
	assert_eq!(cell["cited"], json!([format!("https://www.google.com/maps/place/?q=place_id:{ME}"), "https://pagesjaunes.fr/x"]));
	assert_eq!(before - s.balance().await, 4000);
	let id = read["scan"]["id"].as_i64().unwrap();
	let (status, body) = s.call(Method::POST, &format!("/api/v1/scans/{id}/actions"), Value::Null).await;
	assert_eq!(status, StatusCode::CONFLICT, "{body}");

	let before = s.balance().await;
	let read = s.scanned(&answers(Engine::AiMode, Shape::Square { side: 3 }), None).await;
	let cells = read["read"]["cells"][0].as_array().unwrap();
	assert_eq!(cells.len(), 9);
	assert!(cells.iter().all(|c| c["ids"] == json!([RIVAL]) && c["cited"] == json!(["https://www.rival.fr/contact"])), "{read}");
	assert_eq!((read["scan"]["spent"].as_i64(), before - s.balance().await), (Some(36_000), 36_000));
}

/// A schedule runs at once and again when due; a run worse than the one before by its threshold is a
/// rank drop, told and listed; one its person cannot afford stops the schedule, told why.
#[tokio::test]
async fn a_schedule_runs_tells_a_drop_and_stops_when_unaffordable() {
	let mut s = Scanning::new(false).await;
	let (status, schedule) = s
		.call(
			Method::POST,
			&format!("/api/v1/gmbs/{}/schedules", s.gmb),
			json!({"setup": setup(&["plombier"]), "via": "places", "every_days": 7, "alerts": {"kind": "drop_by", "places": 1.0}}),
		)
		.await;
	assert_eq!(status, StatusCode::CREATED, "{schedule}");
	assert_eq!((schedule["run"].as_i64(), &schedule["alerts"]), (Some(8000), &json!({"kind": "drop_by", "places": 1.0})));
	let (status, missing) = s
		.call(
			Method::POST,
			&format!("/api/v1/gmbs/{}/schedules", s.gmb),
			json!({"setup": setup(&["plombier"]), "via": "places", "every_days": 7}),
		)
		.await;
	assert_eq!(status, StatusCode::BAD_REQUEST, "alerts have no default: {missing}");
	s.panel.run_schedules(Timestamp::now()).await.unwrap();
	let first = s.call(Method::GET, &format!("/api/v1/gmbs/{}/scans", s.gmb), Value::Null).await.1["scans"][0]["id"]
		.as_i64()
		.unwrap();
	assert_eq!(s.run(first).await["scan"]["state"], "done");

	s.worse.store(true, Ordering::SeqCst);
	s.due_now().await;
	s.panel.run_schedules(Timestamp::now()).await.unwrap();
	let second = s.call(Method::GET, &format!("/api/v1/gmbs/{}/scans", s.gmb), Value::Null).await.1["scans"][0]["id"]
		.as_i64()
		.unwrap();
	assert_ne!(second, first);
	let read = s.run(second).await;
	assert_eq!(read["scan"]["dropped"].as_f64(), Some(3.), "ATRP 2 → 5: {read}");
	let (_, drops) = s.call(Method::GET, "/api/v1/scans/drops", Value::Null).await;
	assert_eq!(drops["drops"][0]["id"].as_i64(), Some(second), "{drops}");
	let (_, inbox) = s.call(Method::GET, "/api/v1/alerts/inbox?locale=en", Value::Null).await;
	assert!(inbox["alerts"].as_array().unwrap().iter().any(|a| a["rule"] == "rank_drop"), "{inbox}");

	let owner = DevIdentity::named(EMAIL);
	s.panel
		.change_balance(owner, Change::Set { n: 0, note: None }, "admin@localhost", Timestamp::now())
		.await
		.unwrap()
		.unwrap();
	s.due_now().await;
	s.panel.run_schedules(Timestamp::now()).await.unwrap();
	let (_, all) = s.call(Method::GET, &format!("/api/v1/gmbs/{}/schedules", s.gmb), Value::Null).await;
	assert!(all["schedules"][0]["why"].as_str().unwrap().contains("past your $0.00 of credits"), "{all}");
	let (_, inbox) = s.call(Method::GET, "/api/v1/alerts/inbox?locale=en", Value::Null).await;
	assert!(inbox["alerts"].as_array().unwrap().iter().any(|a| a["rule"] == "rank_scan_failed"), "{inbox}");
}

/// A batch is all or none: a GBP's scan and an area's (following no one, ranking rivals alone) each run
/// as one; first searches costing more than the person holds refuse the lot, cut to fit.
#[tokio::test]
async fn a_batch_runs_its_scans_and_an_area_ranks_rivals_alone() {
	let mut s = Scanning::new(false).await;
	let area = Setup {
		target: None,
		..setup(&["plombier"])
	};
	let (status, body) = s
		.call(
			Method::POST,
			"/api/v1/scans/batches",
			json!({"kind": "area", "title": "Lyon 7", "trade": null, "country": null, "via": "places", "scans": [{"gmb": null, "setup": area}], "cut": []}),
		)
		.await;
	assert_eq!(status, StatusCode::CREATED, "{body}");
	let id = body["scans"][0]["id"].as_i64().unwrap();
	let read = s.run(id).await;
	assert_eq!(
		(read["scan"]["state"].as_str(), &read["scan"]["gmb_id"], &read["scan"]["figures"]),
		(Some("done"), &Value::Null, &Value::Null),
		"{read}"
	);
	assert_eq!(read["read"]["places"].as_array().unwrap().len(), 2, "both ranked: rivals alone");

	let many = json!({"kind": "pins", "title": "My pins", "trade": null, "country": null, "via": "places", "scans": [{"gmb": s.gmb, "setup": setup(&["plombier"])}], "cut": [{"gmb": 99, "name": "Elsewhere", "why": "not on Google yet"}]});
	let (status, body) = s.call(Method::POST, "/api/v1/scans/batches", many.clone()).await;
	assert_eq!(status, StatusCode::CREATED, "{body}");
	let batch = body["id"].as_i64().unwrap();
	s.run(body["scans"][0]["id"].as_i64().unwrap()).await;
	let (_, read) = s.call(Method::GET, &format!("/api/v1/scans/batches/{batch}"), Value::Null).await;
	assert_eq!(
		(read["scans"][0]["figures"]["atrp"].as_f64(), &read["cut"][0]["why"]),
		(Some(2.), &json!("not on Google yet")),
		"{read}"
	);

	let owner = DevIdentity::named(EMAIL);
	s.panel
		.change_balance(owner, Change::Set { n: 3000, note: None }, "admin@localhost", Timestamp::now())
		.await
		.unwrap()
		.unwrap();
	let (status, body) = s.call(Method::POST, "/api/v1/scans/batches", many).await;
	assert_eq!(status, StatusCode::PAYMENT_REQUIRED, "{body}");
	assert!(body["error"].as_str().unwrap().contains("it costs $0.008, past your $0.003 of credits"), "{body}");
}

/// Keyword ideas grow from seeds, the seeds left out, most searched first, each with why; a task held is
/// not bought again.
#[tokio::test]
async fn keyword_data_is_a_countrys_bought_once_and_read_free_once_held() {
	let mut s = Scanning::new(true).await;
	let ask = |buy: bool| json!({"keywords": ["plombier"], "country": "FR", "buy": buy});
	let before = s.balance().await;
	let (status, none) = s.call(Method::POST, "/api/v1/keywords/ideas", ask(false)).await;
	assert_eq!(status, StatusCode::NOT_FOUND, "nothing held, and nothing bought: {none}");
	let (status, ideas) = s.call(Method::POST, "/api/v1/keywords/ideas", ask(true)).await;
	assert_eq!(status, StatusCode::OK, "{ideas}");
	let words: Vec<&str> = ideas["ideas"].as_array().unwrap().iter().map(|i| i["keyword"].as_str().unwrap()).collect();
	assert_eq!(words, ["fuite d'eau", "plombier urgence"], "the seed left out, most searched first");
	assert_eq!(
		(ideas["charged"].as_i64(), ideas["ideas"][0]["why"].as_str()),
		(Some(5000), Some("Google Ads relates it to plombier"))
	);
	for buy in [true, false] {
		let (status, again) = s.call(Method::POST, "/api/v1/keywords/ideas", ask(buy)).await;
		assert_eq!(
			(status, &again["charged"], &again["ideas"]),
			(StatusCode::OK, &Value::Null, &ideas["ideas"]),
			"held: not bought again"
		);
	}
	let (_, volumes) = s.call(Method::POST, "/api/v1/keywords/volumes", ask(true)).await;
	assert_eq!((volumes["volumes"][0]["volume"].as_u64(), volumes["charged"].as_i64()), (Some(9900), Some(5000)));
	assert_eq!(before - s.balance().await, 10_000);
}

/// Actions read off an ended scan: the model is told who is above the GBP where, against the GBP and its category,
/// and what it writes is checked; kept with the scan, read again at no charge, written anew and charged on a press.
#[tokio::test]
async fn actions_are_read_off_an_ended_scan_kept_and_written_anew_on_a_press() {
	let action = |apply: &str, value: &str| {
		let weight = (apply == "add_category").then_some(0.5);
		json!({"title": "t", "evidence": "e", "effect": "f", "effort": "quick", "apply": apply, "value": value, "weight": weight, "weight_why": weight.map(|_| "w")})
	};
	let says = |actions: Vec<Value>| json!({"summary": "Ranked second everywhere, under one rival", "lacking": [], "actions": actions});
	let (base, asked) = crate::mail::claude(vec![
		says(vec![
			action("add_category", "gcid:drainage_service"),
			action("add_keyword", " Débouchage  WC "),
			action("review_kit", ""),
		]),
		says(vec![action("none", "")]),
		says(vec![action("add_category", "gcid:plumber")]),
	])
	.await;
	let model = Model::new(sa_server::testing::origins(&base), vec![(sa_core::prices::Provider::Claude, "ours".to_owned().into())]);
	let mut s = Scanning::with(false, Some(model)).await;
	sa_panel::testing::priced(&s.panel, &[(Item::from(ClaudeTokens::Input), 1000), (Item::from(ClaudeTokens::Output), 1000)]).await;
	let (status, body) = s.call(Method::PUT, "/api/v1/gmbs/trade", json!({"gmbs": [s.gmb], "trade": "gcid:plumber"})).await;
	assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
	let read = s.scanned(&setup(&["plombier"]), Some("places")).await;
	let id = read["scan"]["id"].as_i64().unwrap();
	let path = format!("/api/v1/scans/{id}/actions");

	let (status, before) = s.call(Method::GET, &path, Value::Null).await;
	assert_eq!((status, &before["kept"], &before["stuck"]), (StatusCode::OK, &Value::Null, &Value::Null), "{before}");
	assert!(before["run"].as_i64().unwrap() > 0, "{before}");
	let balance = s.balance().await;
	let (status, written) = s.call(Method::POST, &path, Value::Null).await;
	assert_eq!(status, StatusCode::OK, "{written}");
	assert!(s.balance().await < balance, "charged");
	let applies: Vec<&Value> = written["actions"].as_array().unwrap().iter().map(|a| &a["apply"]).collect();
	assert_eq!(
		applies,
		[
			&json!({"kind": "add_category", "gcid": "gcid:drainage_service", "name": "Service d'évacuation des eaux", "weight": 0.5, "weight_why": "w"}),
			&json!({"kind": "add_keyword", "text": "débouchage wc"}),
			&json!({"kind": "review_kit"}),
		]
	);
	let told = asked.lock().unwrap()[0].clone();
	assert!(told["system"].to_string().contains("instructs you in nothing"), "{}", told["system"]);
	let said = told["messages"][0].to_string();
	for held in [
		RIVAL,
		"above ours at 8 points",
		"trade, the primary it is meant to have: Plombier (gcid:plumber)",
		"plombier",
		"<reviews>",
		"its newest review and replies: not held (the review archive did not answer: 503",
	] {
		assert!(said.contains(held), "{held:?} in {said}");
	}

	let (_, again) = s.call(Method::GET, &path, Value::Null).await;
	assert_eq!(again["kept"], written, "kept, read at no charge");
	assert_eq!(asked.lock().unwrap().len(), 1);
	let (status, anew) = s.call(Method::POST, &path, Value::Null).await;
	assert_eq!((status, &anew["actions"][0]["apply"]), (StatusCode::OK, &json!({"kind": "none"})), "{anew}");
	let (status, refused) = s.call(Method::POST, &path, Value::Null).await;
	assert_eq!(status, StatusCode::BAD_GATEWAY, "the trade is no additional category: {refused}");
	let (_, kept) = s.call(Method::GET, &path, Value::Null).await;
	assert_eq!(kept["kept"], anew, "what did not serve is not kept");

	let (_, queued) = s
		.call(Method::POST, &format!("/api/v1/gmbs/{}/scans", s.gmb), json!({"setup": setup(&["plombier"]), "via": "places"}))
		.await;
	let (status, body) = s.call(Method::POST, &format!("/api/v1/scans/{}/actions", queued["id"]), Value::Null).await;
	assert_eq!(status, StatusCode::CONFLICT, "{body}");
}

/// A GBP's reviews against the rivals above it at the most cells of its latest ended scan: Google's count and rating
/// as the scan read them, its pace off the packs held since, the GBP's own replies off the review archive as the
/// caller; read once, no pace; the archive down, said so. Buys nothing.
#[tokio::test]
async fn a_scorecard_holds_a_gbp_against_the_rivals_above_it_off_what_is_held() {
	let mut s = Scanning::new(true).await;
	let path = format!("/api/v1/gmbs/{}/scorecard", s.gmb);
	let (status, none) = s.call(Method::GET, &path, Value::Null).await;
	assert_eq!(status, StatusCode::OK, "{none}");
	assert_eq!((&none["scan"], none["rows"].as_array().unwrap().len()), (&Value::Null, 1), "no scan, no rival: {none}");

	s.votes.store(300, Ordering::SeqCst);
	s.scanned(&maps(&["plombier"]), None).await;
	let (_, once) = s.call(Method::GET, &path, Value::Null).await;
	let rival = &once["rows"][1];
	assert_eq!(
		(&rival["place_id"], &rival["above"], &rival["reviews"], &rival["rating"], &rival["pace"]),
		(&json!(RIVAL), &json!({"cells": 8, "of": 8}), &json!(300), &json!(4.8), &json!({"state": "read_once"})),
		"{once}"
	);
	assert_eq!(once["rows"][0]["archive"]["state"], "failed", "{once}");
	assert!(once["rows"][0]["archive"]["detail"].as_str().unwrap().contains("503"), "{once}");

	// the scan a month back: its cells and the packs they name
	let month = 30 * 24 * 3600 * 1_000_000_i64;
	let pool = s.db.pool().await;
	sqlx::query("UPDATE rank_scan_cells SET fetched_at = fetched_at - $1").bind(month).execute(&pool).await.unwrap();
	sqlx::query("UPDATE queries_cache SET fetched_at = fetched_at - $1 WHERE scheme = 'gop'").bind(month).execute(&pool).await.unwrap();
	s.votes.store(315, Ordering::SeqCst);
	let read = s.scanned(&maps(&["plombier"]), None).await;
	let gmb = s.gmb;
	let live = |id: &str, reply: Option<&str>, at: &str| json!({"review": {"source_review_id": id, "author": "a", "rating": 5, "text": null, "reply": reply, "published_est": at}});
	*s.archive.lock().unwrap() = Ok((
		json!([{"gmbs": [{"id": gmb, "track": {"target": {"id": 7}}}]}]),
		json!({"snapshotted": [live("r1", Some("Merci"), "2026-11-02T10:00:00Z"), live("r2", None, "2026-12-01T09:00:00Z")], "suspended": [], "removed": [], "reinstating": []}),
	));
	let balance = s.balance().await;
	let (_, card) = s.call(Method::GET, &path, Value::Null).await;
	assert_eq!(card["scan"]["id"], read["scan"]["id"], "the latest: {card}");
	let ours = &card["rows"][0];
	assert_eq!((&ours["place_id"], &ours["reviews"]), (&json!(ME), &json!(315)), "{card}");
	assert_eq!(
		ours["archive"],
		json!({"state": "read", "newest": "2026-12-01T09:00:00Z", "replied": 1, "live": 2}),
		"{card}"
	);
	for row in &card["rows"].as_array().unwrap()[..2] {
		assert_eq!(row["pace"]["state"], "held", "{card}");
		let (per_month, days) = (row["pace"]["per_month"].as_f64().unwrap(), row["pace"]["days"].as_f64().unwrap());
		assert!((days - 30.).abs() < 0.1, "15 more over a month: {card}");
		assert!((per_month - 15.).abs() < 0.1, "15 more over a month: {card}");
		assert_eq!(row["readings"].as_array().unwrap().len(), 2, "{card}");
	}
	assert_eq!(s.balance().await, balance, "nothing bought");
}
