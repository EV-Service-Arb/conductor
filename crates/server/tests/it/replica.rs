//! A profile replica (docs/ARCHITECTURE.md, Profile replica): a dev conductor opens one person's account pulled from
//! upstream, and what is written there goes back up, durably, row by row against what it pulled; what one side's
//! migrations alone touch does not sync.

use std::{
	path::{Path, PathBuf},
	sync::Arc,
};

use axum::{
	Router,
	body::Body,
	http::{Method, StatusCode},
};
use sa_panel::{
	Panel,
	import::Export,
	live::Bus,
	replica::{Link, Upstream},
	seal::DataKey,
	store::{Store, replica},
	testing::{FakeBank, TestDb, admin, operator, panel, panel_with, priced},
};
use sa_server::{
	concierge::DevIdentity,
	testing::{self, Browser},
};
use serde_json::{Value, json};

const ANN: &str = "ann@localhost";
const BOB: &str = "bob@localhost";
const PLUMBER: &str = "/api/v1/categories/gcid:plumber/FR";
const VERIFIER: &str = "a-verifier-of-forty-three-or-more-characters-0123456789";
const REDIRECT: &str = "http://127.0.0.1:1/callback";

/// Plombier's settings, a keyword weighed `w`.
fn settings(w: f64) -> Value {
	json!({
		"keywords": [{ "text": "plombier", "weight": 1.0 }, { "text": "fuite d'eau", "weight": w }],
		"additional": [], "excluded": { "words": [], "types": [] }, "demand": null,
	})
}

/// Upstream: a conductor on a loopback port, Ann and Bob signed in, each with a plumber; its services one stand-in.
struct Prod {
	_db: TestDb,
	panel: Panel,
	bank: Arc<FakeBank>,
	app: Router,
	origin: String,
	ann: Browser,
	bob: Browser,
	services: testing::Log,
}

impl Prod {
	async fn new(permissions: sa_auth::PermissionSet) -> Self {
		let (services_at, services) = testing::upstream(Router::new()).await;
		let db = TestDb::create().await;
		let bank = Arc::new(FakeBank::default());
		let panel = panel(&db).await.with_bank(bank.clone());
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
		let app = testing::app_with(panel.clone(), permissions, "admin@localhost", &services_at.parse().unwrap(), Default::default());
		let (origin, _) = testing::upstream(app.clone()).await;
		let (mut ann, mut bob) = (Browser::default(), Browser::default());
		ann.sign_in_as(&app, ANN).await;
		bob.sign_in_as(&app, BOB).await;
		for (b, w) in [(&mut ann, 0.5), (&mut bob, 0.9)] {
			let (status, body) = b.call(&app, Method::PUT, &format!("{PLUMBER}?head=none"), Some(settings(w))).await;
			assert_eq!(status, StatusCode::OK, "{body}");
		}
		Self {
			_db: db,
			panel,
			bank,
			app,
			origin,
			ann,
			bob,
			services,
		}
	}

	/// A replica grant `who` consents to for `acting`'s account: its client and refresh token; else the status
	/// the consent page answered.
	async fn grant(&self, who: &mut Browser, acting: &str) -> Result<(String, String), StatusCode> {
		let mut client = Browser::default();
		let registration = json!({ "redirect_uris": [REDIRECT], "client_name": "Profile replica" }).to_string();
		let (_, _, body) = client
			.send_body(&self.app, Method::POST, "/mcp/register", &[("content-type", "application/json")], false, Body::from(registration))
			.await;
		let client_id = serde_json::from_slice::<Value>(&body).unwrap()["client_id"].as_str().unwrap().to_owned();
		let challenge = sa_panel::session::pkce_challenge(VERIFIER);
		let authorize = format!(
			"/mcp/authorize?response_type=code&client_id={client_id}&redirect_uri={}&code_challenge={challenge}&code_challenge_method=S256&state=s&acting={acting}",
			url::form_urlencoded::byte_serialize(REDIRECT.as_bytes()).collect::<String>(),
		);
		let (status, _, page) = who.send_body(&self.app, Method::GET, &authorize, &[], false, Body::empty()).await;
		if status != StatusCode::OK {
			return Err(status);
		}
		assert!(String::from_utf8_lossy(&page).contains("as a replica"), "{}", String::from_utf8_lossy(&page));
		let form = url::form_urlencoded::Serializer::new(String::new())
			.extend_pairs([
				("client_id", client_id.as_str()),
				("redirect_uri", REDIRECT),
				("code_challenge", &challenge),
				("state", "s"),
				("csrf", &who.jar["sa_csrf"].clone()),
				("approval", "ask"),
				("acting", acting),
			])
			.finish();
		let urlencoded = [("content-type", "application/x-www-form-urlencoded")];
		let (status, headers, _) = who.send_body(&self.app, Method::POST, "/mcp/authorize", &urlencoded, false, Body::from(form)).await;
		assert_eq!(status, StatusCode::SEE_OTHER);
		let back = url::Url::parse(headers["location"].to_str().unwrap()).unwrap();
		let code = back.query_pairs().find(|(k, _)| k == "code").unwrap().1.into_owned();
		let exchange = url::form_urlencoded::Serializer::new(String::new())
			.extend_pairs([
				("grant_type", "authorization_code"),
				("client_id", client_id.as_str()),
				("code", &code),
				("code_verifier", VERIFIER),
				("redirect_uri", REDIRECT),
			])
			.finish();
		let (status, _, body) = client.send_body(&self.app, Method::POST, "/mcp/token", &urlencoded, false, Body::from(exchange)).await;
		assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
		let pair: Value = serde_json::from_slice(&body).unwrap();
		Ok((client_id, pair["refresh_token"].as_str().unwrap().to_owned()))
	}

	async fn ann_grants(&mut self, acting: &str) -> Result<(String, String), StatusCode> {
		let mut ann = std::mem::take(&mut self.ann);
		let granted = self.grant(&mut ann, acting).await;
		self.ann = ann;
		granted
	}

	async fn plumber(&mut self) -> Value {
		let (_, body) = self.ann.call(&self.app, Method::GET, "/api/v1/categories", None).await;
		body["categories"].as_array().unwrap().iter().find(|c| c["trade"]["id"] == "gcid:plumber").cloned().unwrap()
	}
}

/// A profile's state on this machine: its link, its database, whom it signs in as.
struct Profile {
	dir: tempfile::TempDir,
	key: String,
}

impl Profile {
	async fn pull(prod: &mut Prod) -> Self {
		let (client_id, refresh) = prod.ann_grants(ANN).await.unwrap();
		let dir = tempfile::tempdir().unwrap();
		Link {
			origin: prod.origin.parse().unwrap(),
			client_id,
			refresh,
			subject: DevIdentity::named(ANN),
		}
		.write(&dir.path().join("upstream"))
		.unwrap();
		let me = Self {
			dir,
			key: DataKey::generate_hex().unwrap(),
		};
		sa_server::replica::pull(&me.upstream(), &me.db(), &me.dir.path().join("who.json")).await.unwrap();
		let dev = me.open().await;
		me.upstream().install(dev.store(), true).await.unwrap();
		me
	}

	fn db(&self) -> PathBuf {
		self.dir.path().join("panel.db")
	}

	fn upstream(&self) -> Upstream {
		Upstream::open(self.dir.path().join("upstream")).unwrap()
	}

	/// The conductor on this state, as `serve` opens it.
	async fn open(&self) -> Panel {
		let store = Store::open(&self.db(), &self.dir.path().join("history.db"), Bus::default()).await.unwrap();
		panel_with(store, DataKey::from_hex(&self.key).unwrap()).replica_of(self.upstream())
	}

	async fn app(panel: &Panel) -> (Router, Browser) {
		let app = testing::replica_app(panel.clone(), admin(), ANN);
		let mut b = Browser::default();
		b.sign_in_as(&app, ANN).await;
		(app, b)
	}
}

async fn count(db: &Path, sql: &str) -> i64 {
	let pool = sqlx::SqlitePool::connect(&format!("sqlite://{}", db.display())).await.unwrap();
	let n = sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned())).fetch_one(&pool).await.unwrap();
	pool.close().await;
	n
}

/// `b`'s plumber's head as read: its version.
async fn read_head(b: &mut Browser, app: &Router) -> i64 {
	b.call(app, Method::GET, "/api/v1/categories", None).await.1["categories"][0]["head"]["id"]
		.as_i64()
		.expect("set up")
}

#[tokio::test]
async fn a_replica_grant_is_ones_own_or_one_acting_as_lends() {
	let mut prod = Prod::new(admin()).await;
	let (client_id, refresh) = prod.ann_grants(BOB).await.unwrap();
	let (status, pair) = testing::mcp_refresh(&prod.app, &client_id, &refresh).await;
	assert_eq!(status, StatusCode::OK);
	let bearer = format!("Bearer {}", pair["access_token"].as_str().unwrap());
	let (status, _, me) = Browser::default()
		.send_body(&prod.app, Method::GET, "/api/v1/me", &[("authorization", &bearer)], false, Body::empty())
		.await;
	assert_eq!(status, StatusCode::OK);
	let me: Value = serde_json::from_slice(&me).unwrap();
	assert_eq!((me["email"].as_str(), me["acting"]["email"].as_str()), (Some(BOB), Some(ANN)), "Bob's account, Ann at it");
	assert!(
		!me["permissions"].as_array().unwrap().iter().any(|p| p == "sa:own:credentials"),
		"a bound permission is never lent: {me}"
	);

	let mut op = Prod::new(operator()).await;
	assert_eq!(op.ann_grants(BOB).await, Err(StatusCode::FORBIDDEN), "another's account needs acting as members");
	assert!(op.ann_grants(ANN).await.is_ok(), "one's own needs nothing");
}

#[tokio::test]
async fn a_profile_is_its_subjects_rows_and_what_everyone_shares_with_nothing_secret() {
	let mut prod = Prod::new(admin()).await;
	let profile = Profile::pull(&mut prod).await;
	let db = profile.db();
	assert_eq!(count(&db, "SELECT count(*) FROM categories").await, 1, "Ann's plumber, not Bob's");
	assert_eq!(
		count(&db, &format!("SELECT count(*) FROM categories WHERE owner = X'{}'", DevIdentity::named(ANN).simple())).await,
		1
	);
	let pool = sqlx::SqlitePool::connect(&format!("sqlite://{}", db.display())).await.unwrap();
	let people: Vec<String> = sqlx::query_scalar("SELECT email FROM users").fetch_all(&pool).await.unwrap();
	pool.close().await;
	assert_eq!(people, [ANN], "Ann, and whom her rows name: nobody else");
	for secret in ["sessions", "mcp_grants", "mcp_tokens", "sources", "gmail_imap", "user_claude"] {
		assert_eq!(count(&db, &format!("SELECT count(*) FROM {secret}")).await, 0, "{secret} never leaves upstream");
	}
	assert_eq!(count(&db, "SELECT count(*) FROM replica_unsynced").await, 0, "one build on both sides");
	assert!(count(&db, "SELECT count(*) FROM replica_base").await > 0, "every row pulled is a base");
	let who: Value = serde_json::from_slice(&std::fs::read(profile.dir.path().join("who.json")).unwrap()).unwrap();
	assert_eq!(who["email"], ANN);
}

#[tokio::test]
async fn what_is_written_goes_up_even_after_a_crash_and_a_concurrent_edit_is_a_conflict_not_an_overwrite() {
	let mut prod = Prod::new(admin()).await;
	let profile = Profile::pull(&mut prod).await;
	let dev = profile.open().await;
	profile.upstream().install(dev.store(), false).await.unwrap();
	let (app, mut ann) = Profile::app(&dev).await;
	let at = format!("{PLUMBER}?head={}", read_head(&mut ann, &app).await);
	let (status, body) = ann.call(&app, Method::PUT, &at, Some(settings(0.25))).await;
	assert_eq!(status, StatusCode::OK, "{body}");
	assert!(
		count(&profile.db(), "SELECT count(*) FROM upstream_outbox").await >= 2,
		"the head moved and a version added, in the write's own transaction"
	);
	drop((app, dev)); // no shutdown, no flush

	let dev = profile.open().await;
	profile.upstream().install(dev.store(), false).await.unwrap();
	assert!(profile.upstream().drain(dev.store()).await.unwrap() >= 2);
	assert_eq!(count(&profile.db(), "SELECT count(*) FROM upstream_outbox").await, 0, "nothing held");
	let plumber = prod.plumber().await;
	assert_eq!(plumber["head"]["keywords"][1]["weight"], 0.25, "upstream holds the replica's edit: {plumber}");
	let (_, bob) = prod.bob.call(&prod.app, Method::GET, "/api/v1/categories", None).await;
	assert_eq!(bob["categories"][0]["head"]["keywords"][1]["weight"], 0.9, "Bob's untouched");

	let at = format!("{PLUMBER}?head={}", read_head(&mut prod.ann, &prod.app).await);
	let (status, _) = prod.ann.call(&prod.app, Method::PUT, &at, Some(settings(0.75))).await;
	assert_eq!(status, StatusCode::OK);
	let (_, history) = prod.ann.call(&prod.app, Method::GET, &format!("{PLUMBER}/history"), None).await;
	let (app, mut ann) = Profile::app(&dev).await;
	let at = format!("{PLUMBER}?head={}", read_head(&mut ann, &app).await);
	let (status, _) = ann.call(&app, Method::PUT, &at, Some(settings(0.1))).await;
	assert_eq!(status, StatusCode::OK);
	profile.upstream().drain(dev.store()).await.unwrap();
	assert_eq!(prod.plumber().await["head"]["keywords"][1]["weight"], 0.75, "upstream's edit stands");
	assert_eq!(
		prod.ann.call(&prod.app, Method::GET, &format!("{PLUMBER}/history"), None).await.1,
		history,
		"nothing of the push went: no move upstream's history did not make"
	);
	assert!(profile.upstream().state(dev.store()).await.unwrap().pending > 0, "the rest waits on the conflict");
	let state = profile.upstream().state(dev.store()).await.unwrap();
	let [conflict] = state.conflicts.as_slice() else {
		panic!("one conflict: {:?}", state.conflicts.iter().map(|c| &c.tbl).collect::<Vec<_>>())
	};
	assert_eq!((conflict.tbl.as_str(), conflict.section.as_str()), ("categories", "Categories"));

	assert!(profile.upstream().resolve(dev.store(), &conflict.tbl, &conflict.pk, true).await.unwrap(), "upstream's taken");
	let (_, mine) = ann.call(&app, Method::GET, "/api/v1/categories", None).await;
	assert_eq!(mine["categories"][0]["head"]["id"], prod.plumber().await["head"]["id"], "the head upstream's");
	assert!(profile.upstream().state(dev.store()).await.unwrap().conflicts.is_empty());
}

#[tokio::test]
async fn a_table_one_sides_migrations_alone_touch_does_not_sync_and_is_written_only_once_accepted() {
	let mut prod = Prod::new(admin()).await;
	let profile = Profile::pull(&mut prod).await;
	let dev = profile.open().await;
	let mut head = prod.panel.replica_head().await.unwrap();
	let premises = head.migrations.iter().rposition(|m| m.tables.contains("premises")).unwrap();
	head.migrations.remove(premises); // this build's alone
	head.migrations.push(replica::Migration {
		version: 29_991_231_000_000,
		checksum: "00".into(),
		tables: ["kits".to_owned()].into(),
	}); // upstream's alone
	let mut conn = dev.store().pool().acquire().await.unwrap();
	let unsynced = replica::install(&mut conn, &head).await.unwrap();
	drop(conn);
	assert!(unsynced.contains("premises"), "{unsynced:?}");
	assert!(unsynced.contains("kits"), "{unsynced:?}");
	let state = profile.upstream().state(dev.store()).await.unwrap();
	assert!(state.unsynced.iter().any(|s| s.section == "Premises"), "named by section");

	let spec: sa_panel::premises::Spec = serde_json::from_value(json!({ "name": "Depot", "at": { "lat": 45.77, "lng": 3.08 }, "note": null })).unwrap();
	let ann = DevIdentity::named(ANN);
	let refused = dev.import_premises(ann, vec![spec.clone()], jiff::Timestamp::now()).await;
	assert!(format!("{refused:?}").contains("does not sync"), "refused until accepted: {refused:?}");
	let tables: Vec<String> = state.unsynced.iter().flat_map(|s| s.tables.clone()).collect();
	assert!(profile.upstream().accept(dev.store(), &tables).await.unwrap());
	assert!(
		!profile.upstream().accept(dev.store(), &["categories".to_owned()]).await.unwrap(),
		"a table that syncs is no table to accept"
	);
	assert_eq!(dev.import_premises(ann, vec![spec], jiff::Timestamp::now()).await.unwrap().unwrap(), 1);
	assert_eq!(count(&profile.db(), "SELECT count(*) FROM upstream_outbox WHERE tbl = 'premises'").await, 0, "written here alone");

	// upstream redeployed since: the push is answered `moved`, and its head read again
	let (app, mut b) = Profile::app(&dev).await;
	let at = format!("{PLUMBER}?head={}", read_head(&mut b, &app).await);
	let (status, _) = b.call(&app, Method::PUT, &at, Some(settings(0.3))).await;
	assert_eq!(status, StatusCode::OK);
	assert_eq!(profile.upstream().flush(dev.store()).await.unwrap(), 0, "moved: nothing went");
	assert!(profile.upstream().state(dev.store()).await.unwrap().unsynced.is_empty(), "upstream's head as it is: one build");
	assert!(profile.upstream().drain(dev.store()).await.unwrap() > 0);
	assert_eq!(prod.plumber().await["head"]["keywords"][1]["weight"], 0.3);
}

#[tokio::test]
async fn what_only_upstream_holds_is_answered_by_upstream_as_the_subject_never_on_this_sides_sign_in() {
	let mut prod = Prod::new(admin()).await;
	let profile = Profile::pull(&mut prod).await;
	let dev = profile.open().await;
	let (app, mut ann) = Profile::app(&dev).await;
	let ann_id = DevIdentity::named(ANN);

	let (status, body) = prod
		.ann
		.call(&prod.app, Method::POST, &format!("/api/v1/admin/tokens/{ann_id}"), Some(json!({ "set": 777, "note": null })))
		.await;
	assert_eq!(status, StatusCode::OK, "{body}");
	let (status, tokens) = ann.call(&app, Method::GET, "/api/v1/tokens", None).await;
	assert_eq!(status, StatusCode::OK, "{tokens}");
	assert_eq!(tokens["credits"], 777, "the ledger is upstream's: {tokens}");
	let (status, connections) = ann.call(&app, Method::GET, "/api/v1/me/connections", None).await;
	assert_eq!(status, StatusCode::FORBIDDEN, "upstream's answer to a grant: {connections}");

	let (status, _) = ann.call(&app, Method::GET, "/api/sites/leads?limit=1", None).await;
	assert_eq!(status, StatusCode::OK);
	let seen = prod.services.lock().unwrap().pop().expect("the service was asked");
	assert_eq!(seen.path_and_query, "/api/v1/leads?limit=1");
	assert!(!seen.headers.contains_key("cookie"), "no cookie of either side goes up");
	let sa_auth::Principal::User(user) = seen.assertion(sa_auth::Service::Sites, None).principal else {
		panic!("a user's call")
	};
	assert_eq!(user.sub, ann_id.to_string(), "upstream vouches for the subject");

	let before = prod.services.lock().unwrap().len();
	let (status, _, _) = ann.send_body(&app, Method::POST, "/api/sites/leads", &[], false, Body::empty()).await;
	assert_eq!(status, StatusCode::FORBIDDEN, "a write without this side's CSRF");
	let (status, _, _) = ann.send_body(&app, Method::GET, "/api/sites/%2e%2e/v1/me", &[], false, Body::empty()).await;
	assert_eq!(status, StatusCode::BAD_REQUEST, "nothing reaches above its prefix");
	let (status, _, _) = Browser::default().send_body(&app, Method::GET, "/api/v1/tokens", &[], false, Body::empty()).await;
	assert_eq!(status, StatusCode::UNAUTHORIZED, "signed in here first");
	assert_eq!(prod.services.lock().unwrap().len(), before, "none of them went up");
}

#[tokio::test]
async fn the_queries_cache_crosses_the_link_both_ways_for_whom_upstream_lets_sync_it() {
	use sa_core::queries_cache::{Key, Scheme};
	let at = jiff::Timestamp::from_second(1_800_000_000).unwrap();
	async fn keep(store: &Store, request: &str, at: jiff::Timestamp) {
		store.keep_query(Scheme::Places, Key::of(request), r#"{"places":[]}"#, request, None, at).await.unwrap().unwrap();
	}

	let mut prod = Prod::new(admin()).await;
	let profile = Profile::pull(&mut prod).await;
	let dev = profile.open().await;
	keep(prod.panel.store(), "prod's", at).await;
	keep(dev.store(), "the replica's", at).await;
	keep(dev.store(), "prod's", at.checked_add(jiff::SignedDuration::from_secs(60)).unwrap()).await;
	assert_eq!(profile.upstream().sync_queries(dev.store()).await.unwrap(), (2, 1), "each lacked what the other bought");
	assert_eq!(prod.panel.store().queries_index().await.unwrap(), dev.store().queries_index().await.unwrap());
	assert_eq!(profile.upstream().sync_queries(dev.store()).await.unwrap(), (0, 0), "nothing lacked twice");

	let mut prod = Prod::new(operator()).await;
	let profile = Profile::pull(&mut prod).await;
	let dev = profile.open().await;
	keep(dev.store(), "the replica's", at).await;
	let refused = profile.upstream().sync_queries(dev.store()).await.unwrap_err();
	assert!(refused.to_string().contains("403"), "{refused:?}");
	assert!(prod.panel.store().queries_index().await.unwrap().is_empty(), "nothing taken");
}

#[tokio::test]
async fn a_replicas_spend_is_priced_and_taken_upstream_as_whoever_started_it_there_and_never_by_an_mcp_client() {
	use sa_wire::prices::{ClaudeTokens, Item, Spender, Start, Wallet};
	use strum::VariantArray;
	let mut prod = Prod::new(admin()).await;
	let ann = DevIdentity::named(ANN);
	let claude: Vec<(Item, i64)> = ClaudeTokens::VARIANTS.iter().map(|v| (Item::Claude(*v), 3)).collect();
	priced(&prod.panel, &claude).await; // 3 000 µ$ a million tokens
	prod.panel
		.apply_scope(
			&[sa_panel::scope::Told::Subject {
				user_id: ann,
				auth_subject: "ann".to_owned(),
			}],
			1,
		)
		.await
		.unwrap();
	prod.bank.fund("ann", 2_000);
	prod.panel
		.change_balance(ann, sa_panel::tokens::Change::Set { n: 1_000, note: None }, "admin@localhost", jiff::Timestamp::now())
		.await
		.unwrap()
		.unwrap();
	let profile = Profile::pull(&mut prod).await;
	let dev = profile.open().await;
	assert_eq!(
		dev.replica_prices().await.unwrap(),
		prod.panel.replica_prices().await.unwrap(),
		"the replica checks its reach at upstream's prices"
	);
	let by = |start| Spender::new(Wallet { user: ann, start });
	let used = std::array::from_fn(|i| (Item::Claude(ClaudeTokens::VARIANTS[i]), if i == 0 { 1_000_000 } else { 0 }));

	let mut tab = dev.model_tab(by(Start::Person), "answer-1", "An answer", &[used], jiff::Timestamp::now()).await.unwrap().unwrap();
	dev.model_used(by(Start::Person), "claude", used, Some(&mut tab), jiff::Timestamp::now()).await.unwrap();
	assert_eq!(tab.charged, 3_000, "upstream's price, the replica holding none of its own");
	let money = prod.panel.tokens(ann, jiff::Timestamp::now()).await.unwrap().unwrap();
	assert_eq!(money.credits, 0, "upstream's credits first");
	prod.panel.send_debits(jiff::Timestamp::now()).await.unwrap();
	let [debit] = prod.bank.charged().try_into().unwrap();
	assert_eq!((debit.usd_micros, debit.by_person), (2_000, true), "then their SA account, a person's click there");
	assert_eq!(count(&profile.db(), "SELECT count(*) FROM debits").await, 0, "nothing spent on the replica's own books");

	for start in [Start::Person, Start::Automation] {
		let refused = dev.model_tab(by(start), "answer-2", "An answer", &[used], jiff::Timestamp::now()).await.unwrap().unwrap_err();
		assert!(
			matches!(&refused, sa_panel::Refused::Unaffordable(unpaid) if unpaid.sa_balance),
			"whoever starts it, an SA account with nothing on it is what lacks: {refused:?}"
		);
	}

	let mcp = testing::mcp_grant(&prod.app, "ask").await;
	let reach = json!({ "start": "person", "how": "reach", "of": [], "unshared": false, "key": "", "label": null }).to_string();
	let bearer = format!("Bearer {}", mcp.access);
	let (status, _, _) = Browser::default()
		.send_body(
			&prod.app,
			Method::POST,
			"/api/v1/replica/spend",
			&[("authorization", &bearer), ("content-type", "application/json")],
			false,
			Body::from(reach.clone()),
		)
		.await;
	assert_eq!(status, StatusCode::FORBIDDEN, "an MCP client's grant spends nothing through the replica's path");
	let (status, _) = prod.ann.call(&prod.app, Method::POST, "/api/v1/replica/spend", Some(serde_json::from_str(&reach).unwrap())).await;
	assert_eq!(status, StatusCode::FORBIDDEN, "nor does a browser's session");
}
