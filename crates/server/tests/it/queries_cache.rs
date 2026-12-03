//! The queries cache's store: a claim holds a key while it is bought, every version of an answer is
//! kept, and two conductors' databases synced by the binary's `queries-cache` commands drop none.

use std::collections::BTreeSet;

use jiff::{SignedDuration, Timestamp};
use sa_core::queries_cache::{self, Claim, Key, Scheme, Stored};
use sa_panel::testing::TestDb;
use serde_json::json;

#[tokio::test]
async fn a_claim_holds_until_its_lease_lapses_and_the_newest_answer_stays() {
	let db = TestDb::create().await;
	let store = db.store().await;
	let request = "GET claimed";
	let (scheme, k) = (Scheme::Gop, Key::of(request));
	let t0 = Timestamp::now();
	assert!(matches!(store.claim_query(scheme, k, None, t0).await.unwrap(), Claim::Granted { .. }));
	assert!(matches!(store.claim_query(scheme, k, None, t0).await.unwrap(), Claim::Held { .. }));
	let lapsed = t0 + queries_cache::LEASE + SignedDuration::from_secs(1);
	assert!(matches!(store.claim_query(scheme, k, None, lapsed).await.unwrap(), Claim::Granted { .. }), "its holder died");

	store.keep_query(scheme, k, r#"{"v":2}"#, request, None, t0).await.unwrap().unwrap();
	store
		.keep_query(scheme, k, r#"{"v":1}"#, request, None, t0 - SignedDuration::from_secs(60))
		.await
		.unwrap()
		.unwrap();
	let Claim::Stored(kept) = store.claim_query(scheme, k, None, lapsed).await.unwrap() else {
		panic!("an answer is kept")
	};
	assert_eq!(kept.answer, json!({"v": 2}), "an older answer never replaces a newer one");
	assert!(
		matches!(
			store.claim_query(scheme, k, Some(t0 + SignedDuration::from_secs(1)), lapsed).await.unwrap(),
			Claim::Granted { .. }
		),
		"an answer older than the reader takes is as good as none"
	);
	assert_eq!(store.cached_query(Scheme::Places, k).await.unwrap(), None, "schemes are apart");
}

/// Versions of one answer arriving in any order: the newest is served, every older one is held
/// beside it, the same one twice is held once, and none is kept under a key that is not its
/// request's digest.
#[tokio::test]
async fn every_version_of_an_answer_is_held_and_the_newest_served() {
	let db = TestDb::create().await;
	let store = db.store().await;
	let request = "GET versions";
	let k = Key::of(request);
	let t = |minute: i64| Timestamp::from_second(1_800_000_000 + minute * 60).unwrap();
	for (v, at) in [(1, t(0)), (3, t(2)), (2, t(1)), (3, t(2))] {
		store.keep_query(Scheme::Gop, k, &json!({ "v": v }).to_string(), request, None, at).await.unwrap().unwrap();
	}
	assert_eq!(
		store.cached_query(Scheme::Gop, k).await.unwrap(),
		Some(Stored {
			answer: json!({ "v": 3 }),
			fetched_at: t(2)
		})
	);
	assert_eq!(store.queries_index().await.unwrap(), [0, 1, 2].map(|m| (Scheme::Gop, k, t(m))).into());
	for (v, at) in [(1, t(0)), (2, t(1))] {
		let held = store.query_version(Scheme::Gop, k, at).await.unwrap().unwrap();
		assert_eq!((held.answer, held.request.as_str()), (json!({ "v": v }), request), "an older version keeps its request");
	}
	assert!(
		store.keep_query(Scheme::Gop, Key([0; 32]), "{}", request, None, t(3)).await.unwrap().is_err(),
		"a key is its request's SHA-256"
	);
	assert_eq!(store.queries_index().await.unwrap().len(), 3);
}

/// `panel queries-cache <args>` on `db`, `stdin` fed to it; its stdout.
fn panel(db: &TestDb, args: &[&str], stdin: &[u8]) -> String {
	use std::io::Write;
	let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_panel"))
		.arg("queries-cache")
		.args(args)
		.env_clear()
		.env("PANEL_DB_PATH", db.path())
		.env("PANEL_HISTORY_DB_PATH", db.history())
		.stdin(std::process::Stdio::piped())
		.stdout(std::process::Stdio::piped())
		.stderr(std::process::Stdio::piped())
		.spawn()
		.expect("running the panel binary");
	child.stdin.take().unwrap().write_all(stdin).unwrap();
	let out = child.wait_with_output().unwrap();
	assert!(out.status.success(), "queries-cache {args:?}: {}", String::from_utf8_lossy(&out.stderr));
	String::from_utf8(out.stdout).unwrap()
}

/// What one conductor holds that another lacks, exported against the other's index and imported
/// there, as `scripts/queries-cache-sync.sh` runs it: the other ends with every version either
/// held, as of when each was fetched, its own newer ones still served.
#[tokio::test]
async fn a_sync_leaves_the_target_with_every_version_either_held() {
	let (here, there) = (TestDb::create().await, TestDb::create().await);
	let t = |minute: i64| Timestamp::from_second(1_800_000_000 + minute * 60).unwrap();
	let keep = async |db: &TestDb, request: &str, v: i64, at: Timestamp| {
		db.store()
			.await
			.keep_query(Scheme::Gop, Key::of(request), &json!({ "v": v }).to_string(), request, None, at)
			.await
			.unwrap()
			.unwrap();
	};
	keep(&here, "both", 1, t(0)).await;
	keep(&there, "both", 1, t(0)).await;
	keep(&here, "here", 1, t(0)).await;
	keep(&here, "here", 2, t(1)).await;
	keep(&there, "newer there", 2, t(5)).await;
	keep(&here, "newer there", 1, t(1)).await;
	let union: BTreeSet<_> = here
		.store()
		.await
		.queries_index()
		.await
		.unwrap()
		.into_iter()
		.chain(there.store().await.queries_index().await.unwrap())
		.collect();

	let index = panel(&there, &["index"], b"");
	let file = std::env::temp_dir().join(format!("queries_index_{}", uuid::Uuid::now_v7().simple()));
	std::fs::write(&file, &index).unwrap();
	let lacking = panel(&here, &["export", "--except", file.to_str().unwrap()], b"");
	std::fs::remove_file(&file).unwrap();
	assert_eq!(lacking.lines().count(), 3, "what both hold is not sent: {lacking}");
	panel(&there, &["import"], lacking.as_bytes());

	let there = there.store().await;
	assert_eq!(there.queries_index().await.unwrap(), union);
	assert_eq!(there.cached_query(Scheme::Gop, Key::of("newer there")).await.unwrap().unwrap().answer, json!({ "v": 2 }));
	assert_eq!(
		there.cached_query(Scheme::Gop, Key::of("here")).await.unwrap(),
		Some(Stored {
			answer: json!({ "v": 2 }),
			fetched_at: t(1)
		})
	);
}

/// Placement's node is noted beside a gop answer the first time it is served, with the mask it was
/// asked with, and found by where it stands.
#[tokio::test]
async fn a_node_is_kept_with_its_first_mask_and_found_by_where_it_stands() {
	use gmaps_optimal_placement_core::{Node, grid::Bbox};

	let db = TestDb::create().await;
	let store = db.store().await;
	let node = Node {
		at: [45.78, 3.07],
		tile: Bbox {
			lat: [45.777, 45.783],
			lon: [3.066, 3.074],
		},
		step_m: 600.,
		raw_m: 612.5,
	};
	let key = Key::of("gop x");
	assert_eq!(store.asked_from(key, "places.id", &node).await.unwrap(), "places.id");
	assert_eq!(store.asked_from(key, "places.*", &node).await.unwrap(), "places.id", "the first mask stays");
	let within = |west, east| Bbox { lat: [45.7, 45.8], lon: [west, east] };
	assert_eq!(store.gop_nodes(within(3., 3.1)).await.unwrap(), vec![node]);
	assert!(store.gop_nodes(within(3.1, 3.2)).await.unwrap().is_empty());
}

/// A gop version carries the node it was first asked from, so the other end finds it by where it
/// stands; an index read off stdin, as prod's export is fed one over ssh.
#[tokio::test]
async fn a_synced_answer_brings_the_node_it_was_asked_from() {
	use gmaps_optimal_placement_core::{Node, grid::Bbox};

	let (here, there) = (TestDb::create().await, TestDb::create().await);
	let node = Node {
		at: [45.78, 3.07],
		tile: Bbox {
			lat: [45.777, 45.783],
			lon: [3.066, 3.074],
		},
		step_m: 600.,
		raw_m: 612.5,
	};
	let request = "gop asked";
	let at = Timestamp::from_second(1_800_000_000).unwrap();
	let store = here.store().await;
	store.keep_query(Scheme::Gop, Key::of(request), "{}", request, None, at).await.unwrap().unwrap();
	store.asked_from(Key::of(request), "places.id", &node).await.unwrap();

	let lacking = panel(&here, &["export", "--except", "/dev/stdin"], panel(&there, &["index"], b"").as_bytes());
	panel(&there, &["import"], lacking.as_bytes());

	let there = there.store().await;
	assert_eq!(there.gop_nodes(node.tile).await.unwrap(), vec![node]);
	assert_eq!(there.asked_from(Key::of(request), "places.*", &node).await.unwrap(), "places.id");
}
