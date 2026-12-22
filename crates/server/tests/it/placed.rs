//! A conductor over placement's fixture (`gmaps_scan::testing`): Places and DataForSEO stood in for,
//! central Clermont, London and Chamalières drawn, its people signed in.

use std::{
	collections::HashMap,
	sync::{
		Arc,
		atomic::{AtomicBool, AtomicUsize, Ordering},
	},
};

use axum::{
	Json, Router,
	body::Body,
	http::{Method, StatusCode},
	response::IntoResponse,
	routing::post,
};
use gmaps_scan::testing;
use gmaps_scan_core::Cover;
use jiff::Timestamp;
use sa_auth::PermissionSet;
use sa_panel::{
	Panel,
	areas::{Area, Mode},
	import::Export,
	seal::DataKey,
	testing::{TestDb, account, panel_on},
	tokens::Change,
};
use sa_places::{Google, Keys, LatLng};
use sa_server::{
	concierge::DevIdentity,
	placement::Placement,
	testing::{Browser, upstream},
};
use sa_wire::prices::{Item, ListingAsk};
use serde_json::{Value, json};

/// What Places answers a key whose project spent today's quota of searches.
fn spent_quota() -> Value {
	let today = Timestamp::now().as_second().div_euclid(86_400) * 86_400;
	json!({"error": {"code": 429, "message": "Quota exceeded", "status": "RESOURCE_EXHAUSTED", "details": [{"@type": "type.googleapis.com/google.rpc.ErrorInfo", "reason": "RATE_LIMIT_EXCEEDED",
		"metadata": {"consumer": "projects/457304112528", "quota_limit": "SearchTextRequestPerDayPerProject", "window_start_time": today.to_string(), "quota_limit_value": "100"}}]}})
}

pub(crate) struct Conductor {
	_db: TestDb,
	/// Placement's work dir.
	pub(crate) dir: tempfile::TempDir,
	pub(crate) panel: Panel,
	app: Router,
	/// Searches Places answered.
	searched: Arc<AtomicUsize>,
	/// Maps SERPs DataForSEO answered.
	pub(crate) serped: Arc<AtomicUsize>,
	/// Places refuses every search: its project's daily quota is spent.
	pub(crate) spent: Arc<AtomicBool>,
	/// What Places was sent.
	pub(crate) places: sa_server::testing::Log,
	/// Held, Places answers no search: a pull stands at its next listing.
	paused: Arc<tokio::sync::Mutex<()>>,
	people: HashMap<&'static str, Browser>,
	/// Whom `call`, `send`, `pull`, `category` and `balance` act as: the first of the people.
	me: &'static str,
}

impl Conductor {
	/// Placement over its fixture, Places and DataForSEO up, central Clermont drawn, a listing's unit priced
	/// as given (in tokens), each of `people` signed in with `permissions`, holding their µ$. Places answers every first page with one plumber, and the
	/// first of them with a page behind it; DataForSEO's Maps SERP the same plumber.
	pub(crate) async fn new(permissions: PermissionSet, price: i64, people: &[(&'static str, i64)]) -> Self {
		let me = people.first().expect("a conductor is driven by someone").0;
		let db = TestDb::create().await;
		let searched = Arc::<AtomicUsize>::default();
		let spent = Arc::<AtomicBool>::default();
		let paused = Arc::<tokio::sync::Mutex<()>>::default();
		let (counted, behind, quota, pause) = (searched.clone(), Arc::new(AtomicBool::new(true)), spent.clone(), paused.clone());
		let search = move |Json(body): Json<Value>| async move {
			counted.fetch_add(1, Ordering::SeqCst);
			drop(pause.lock().await);
			if quota.load(Ordering::SeqCst) {
				return (StatusCode::TOO_MANY_REQUESTS, Json(spent_quota())).into_response();
			}
			if body.get("pageToken").is_some() {
				return Json(json!({ "places": [] })).into_response();
			}
			let plumber = json!({
				"id": "dupont", "displayName": {"text": "Dupont plombier"}, "rating": 4.5, "userRatingCount": 10,
				"location": {"latitude": testing::CENTER.lat, "longitude": testing::CENTER.lng},
			});
			match behind.swap(false, Ordering::SeqCst) {
				true => Json(json!({ "places": [plumber], "nextPageToken": "t" })).into_response(),
				false => Json(json!({ "places": [plumber] })).into_response(),
			}
		};
		let probe = |axum::extract::Path(id): axum::extract::Path<String>| async move { Json(json!({ "id": id })) };
		let serped = Arc::<AtomicUsize>::default();
		let counted = serped.clone();
		let serp = move || async move {
			counted.fetch_add(1, Ordering::SeqCst);
			let plumber = json!({"type": "maps_search", "rank_group": 1, "place_id": "dupont", "title": "Dupont plombier", "latitude": testing::CENTER.lat,
				"longitude": testing::CENTER.lng, "rating": {"value": 4.5, "votes_count": 10}, "category": "Plombier", "category_ids": ["plumber"]});
			Json(json!({"status_code": 20000, "cost": 0.002, "tasks": [{"status_code": 20000, "result": [{"items_count": 1, "items": [plumber]}]}]}))
		};
		let (places, log) = upstream(
			Router::new()
				.route("/v1/places:searchText", post(search))
				.route("/v1/places/{id}", axum::routing::get(probe))
				.route("/v3/serp/google/maps/live/advanced", post(serp)),
		)
		.await;
		let google = Google::try_new(Keys::new(vec![("house".to_owned(), "k".to_owned())]), Arc::new(sa_places::InOrder), Arc::new(db.store().await))
			.unwrap()
			.spend(true)
			.at(format!("{places}/v1/places"));
		let p = panel_on(
			db.store().await,
			DataKey::from_hex(&DataKey::generate_hex().unwrap()).unwrap(),
			google,
			sa_places::Accounts::new(vec![account("house", Some("k"), None)], sa_panel::testing::slices()),
		);
		p.import_review_archive(Export {
			people: vec![],
			gmails: vec![],
			gmbs: vec![],
			ledger: vec![],
			kickbacks: vec![],
		})
		.await
		.unwrap()
		.unwrap();
		let now = jiff::Timestamp::now();
		sa_panel::testing::priced(
			&p,
			&[
				(Item::Listing(ListingAsk::Places), price),
				(Item::Listing(ListingAsk::PlacesIds), price),
				(Item::Listing(ListingAsk::DataForSeo), price),
			],
		)
		.await;
		let dir = tempfile::tempdir().unwrap();
		testing::fixture(dir.path()).unwrap();
		let (sign_in, forward) = sa_server::testing::conductor(p.clone(), permissions, me, &"http://127.0.0.1:9".parse().unwrap());
		let app = sa_server::http::app(
			sign_in,
			Some(forward),
			None,
			Default::default(),
			None,
			None,
			None,
			sa_server::testing::sandbox(),
			Some(Placement::new(dir.path().to_owned(), sa_server::testing::listings(&places), None, None, None)),
		);
		let mut signed_in = HashMap::new();
		for (email, balance) in people {
			let mut b = Browser::default();
			b.sign_in_as(&app, email).await;
			b.call(&app, Method::GET, "/api/v1/tokens", None).await; // the gate records who they are, whom an area is by
			p.change_balance(DevIdentity::named(email), Change::Set { n: *balance, note: None }, "admin@localhost", now)
				.await
				.unwrap()
				.unwrap();
			signed_in.insert(*email, b);
		}
		let c = Self {
			_db: db,
			dir,
			panel: p.clone(),
			app,
			searched,
			serped,
			spent,
			places: log,
			paused,
			people: signed_in,
			me,
		};
		let chamalieres = Mode::City {
			place: testing::CHAMALIERES.into(),
			cover: Cover::Core,
		};
		for (slug, country, lat, lng, radius_m, mode) in [
			("clermont", "FR", testing::CENTER.lat, testing::CENTER.lng, testing::RADIUS_M as i64, Mode::Point),
			("london", "GB", 51.5, -0.12, 6000, Mode::Point),
			("chamalieres", "FR", 45.774845, 3.064652, 966, chamalieres),
		] {
			let area = Area {
				slug: slug.into(),
				name: slug.into(),
				country: country.into(),
				center: LatLng { lat, lng },
				radius_m,
				city: matches!(mode, Mode::City { .. }).then(|| "ChIJchamalieres".to_owned()),
				mode,
				created_by: DevIdentity::named(me),
				created_at: now,
			};
			sa_panel::store::areas::put_area(&mut c._db.pool().await.acquire().await.unwrap(), &area).await.unwrap();
		}
		c
	}

	pub(crate) async fn send(&mut self, method: Method, uri: &str, body: Value) -> (StatusCode, Vec<u8>) {
		self.send_as(self.me, method, uri, body).await
	}

	async fn send_as(&mut self, who: &str, method: Method, uri: &str, body: Value) -> (StatusCode, Vec<u8>) {
		let body = match body {
			Value::Null => Body::empty(),
			v => Body::from(v.to_string()),
		};
		let b = self.people.get_mut(who).expect("signed in at new");
		let (status, _, bytes) = b.send_body(&self.app, method, uri, &[("content-type", "application/json")], true, body).await;
		(status, bytes.to_vec())
	}

	/// A pull's status, and the searches it ended short of its reach by.
	pub(crate) async fn pull(&mut self, uri: &str) -> (StatusCode, Option<String>) {
		let b = self.people.get_mut(self.me).expect("signed in at new");
		let (status, headers, _) = b.send_body(&self.app, Method::POST, uri, &[("content-type", "application/json")], true, Body::empty()).await;
		(status, headers.get("x-pull-short").map(|h| h.to_str().unwrap().to_owned()))
	}

	/// A pull of `uri` as me, held at its first search while `probe` is read as me and as `who`: its status once let
	/// go, and the two reads.
	pub(crate) async fn mid_pull(&mut self, uri: &str, who: &str, probe: &str) -> (StatusCode, [(StatusCode, Value); 2]) {
		let held = self.paused.clone().lock_owned().await;
		let before = self.searched();
		let [me, them] = self.people.get_disjoint_mut([self.me, who]).map(|b| b.expect("signed in at new"));
		let mut mine = Browser { jar: me.jar.clone() };
		let (app, searched) = (&self.app, &self.searched);
		let pulled = me.send_body(app, Method::POST, uri, &[("content-type", "application/json")], true, Body::empty());
		let probed = async move {
			while searched.load(Ordering::SeqCst) == before {
				tokio::time::sleep(std::time::Duration::from_millis(10)).await;
			}
			let read = async |b: &mut Browser| {
				let (status, _, bytes) = b.send_body(app, Method::GET, probe, &[], true, Body::empty()).await;
				(status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
			};
			let read = [read(&mut mine).await, read(them).await];
			drop(held);
			read
		};
		let ((status, ..), read) = tokio::join!(pulled, probed);
		(status, read)
	}

	pub(crate) async fn call(&mut self, method: Method, uri: &str, body: Value) -> (StatusCode, Value) {
		self.call_as(self.me, method, uri, body).await
	}

	pub(crate) async fn call_as(&mut self, who: &str, method: Method, uri: &str, body: Value) -> (StatusCode, Value) {
		let (status, bytes) = self.send_as(who, method, uri, body).await;
		(status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
	}

	/// `trade` in `country` applied as `settings` says, over its head as read: its head's version id.
	pub(crate) async fn category(&mut self, trade: &str, country: &str, settings: Value) -> i64 {
		let (_, mine) = self.call(Method::GET, "/api/v1/categories", Value::Null).await;
		let head = mine["categories"]
			.as_array()
			.unwrap()
			.iter()
			.find(|c| c["trade"]["id"] == trade && c["country"] == country)
			.map_or("none".to_owned(), |c| c["head"]["id"].to_string());
		let (status, body) = self.call(Method::PUT, &format!("/api/v1/categories/{trade}/{country}?head={head}"), settings).await;
		assert_eq!(status, StatusCode::OK, "{body}");
		body["head"]["id"].as_i64().unwrap()
	}

	pub(crate) async fn balance(&mut self) -> Value {
		self.call(Method::GET, "/api/v1/tokens", Value::Null).await.1["credits"].clone()
	}

	pub(crate) fn searched(&self) -> usize {
		self.searched.load(Ordering::SeqCst)
	}

	/// The ids of the definitions placement studied, as its work dir keeps them for `fit`.
	pub(crate) fn studied(&self) -> Vec<String> {
		let mut ids: Vec<String> = std::fs::read_dir(self.dir.path().join("studies"))
			.unwrap()
			.map(|e| e.unwrap().path().file_stem().unwrap().to_str().unwrap().to_owned())
			.collect();
		ids.sort();
		ids
	}
}
