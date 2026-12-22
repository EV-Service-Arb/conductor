//! A GBP's watch: what Google shows of it, read by review_archive's walks and the gmail's Business Profile grant,
//! compared with what was read before; a change in its log and told to its owner once.

use std::{collections::BTreeMap, sync::Mutex};

use jiff::{SignedDuration, Timestamp};
use sa_alerts::{Rule, Tier};
use sa_auth::{PermissionSet, SA_ADMIN};
use sa_panel::{
	Panel,
	alerts::{Alert, Sought},
	gmbs::{Changed, Event, EventKind, Existing, Field},
	import::Export,
	seal::{DataKey, gmail_business_grant_aad, gmail_business_secret_aad},
	testing::{TestDb, own, panel_with},
	tokens::User,
	watch::{Credentials, Held, Location, Profiles, Standing, Via},
};
use sa_wire::{
	feeds::{Closed, Header, Profile, ProfilePage},
	gbp::Country,
};
use serde_json::json;
use uuid::Uuid;

const PLACE: &str = "ChIJLU7jZClu5kcR4PcOOO6p3I0";

fn now() -> Timestamp {
	"2026-12-22T12:00:00Z".parse().unwrap()
}

fn header(name: &str, phone: &str) -> Header {
	Header {
		name: name.into(),
		category: Some("Plumber".into()),
		address: None,
		phone: Some(phone.into()),
		website: Some("https://dupont.example/".into()),
		hours: vec!["Monday, Open 24 hours".into()],
		closed: None,
	}
}

struct Setup {
	_db: TestDb,
	panel: Panel,
	owner: Uuid,
	gmail: i64,
	gmb: i64,
	key: String,
}

impl Setup {
	async fn new() -> Self {
		let db = TestDb::create().await;
		let key = DataKey::generate_hex().unwrap();
		let panel = panel_with(db.store().await, DataKey::from_hex(&key).unwrap());
		let empty = Export {
			people: vec![],
			gmails: vec![],
			gmbs: vec![],
			ledger: vec![],
			kickbacks: vec![],
		};
		panel.import_review_archive(empty).await.unwrap().unwrap();
		let owner = Uuid::now_v7();
		let seen = User {
			user_id: owner,
			email: "owner@localhost".into(),
			name: "owner".into(),
		};
		panel.user_seen(&seen, now()).await.unwrap();
		let admin: PermissionSet = SA_ADMIN.members.iter().copied().collect();
		panel.alerts_access_seen(owner, &admin, "owner", now()).await.unwrap();
		let gmail = panel.add_gmail(owner, "a@gmail.com", now()).await.unwrap().unwrap().id;
		let existing = Existing {
			gmail_id: gmail,
			place: PLACE.to_owned(),
			state: sa_wire::gbp::OnGoogle::Verified,
			name: Some("Plomberie Dupont".to_owned()),
			country: Some(Country::FR),
			trade: None,
		};
		let gmb = panel.add_gmb(Some(own(owner)), existing, now()).await.unwrap().unwrap().id;
		Self {
			_db: db,
			panel,
			owner,
			gmail,
			gmb,
			key,
		}
	}

	async fn told(&self) -> Vec<Alert> {
		let admin: PermissionSet = SA_ADMIN.members.iter().copied().collect();
		let mut all = self.panel.alerts_inbox(self.owner, &admin, &Sought::default(), sa_alerts::Locale::En).await.unwrap();
		all.retain(|a| matches!(a.rule, Rule::GbpChanged | Rule::GbpStanding));
		all.reverse();
		all
	}

	async fn logged(&self) -> Vec<Event> {
		let mut events: Vec<Event> = self
			.panel
			.gmb_log(self.owner, self.gmb, None, &[EventKind::GoogleChanged, EventKind::Standing], now())
			.await
			.unwrap()
			.unwrap()
			.into_iter()
			.map(|l| l.event)
			.collect();
		events.reverse();
		events
	}

	/// Takes the walks of `headers`, in that order, past the feed's cursor.
	async fn walked(&self, walks: &[(&str, Option<Header>)]) {
		let after = self.panel.profiles_after().await.unwrap();
		let profiles: Vec<Profile> = walks
			.iter()
			.zip(after + 1..)
			.map(|((lang, header), seq)| Profile {
				seq,
				gmb_id: self.gmb,
				seen_at: now() + SignedDuration::from_hours(seq),
				lang: (*lang).to_owned(),
				header: header.clone(),
			})
			.collect();
		let next = profiles.last().map_or(after, |p| p.seq);
		self.panel.take_profiles(ProfilePage { profiles, next }, after, now()).await.unwrap();
	}

	async fn granted(&self) {
		let key = DataKey::from_hex(&self.key).unwrap();
		sqlx::query(
			"INSERT INTO gmail_business (gmail_id, client_id, secret_sealed, grant_sealed, data_key_fp, set_at, granted_at, checked_at) \
			 VALUES ($1, 'c.apps.googleusercontent.com', $2, $3, $4, 0, 0, 0)",
		)
		.bind(self.gmail)
		.bind(key.seal(&gmail_business_secret_aad(self.gmail), b"secret").unwrap())
		.bind(key.seal(&gmail_business_grant_aad(self.gmail), b"refresh").unwrap())
		.bind(key.fingerprint().to_vec())
		.execute(&self.panel.store().pool().clone())
		.await
		.unwrap();
	}
}

#[tokio::test]
async fn a_change_a_walk_reads_is_logged_and_told_once() {
	let s = Setup::new().await;
	s.walked(&[("en", Some(header("Plomberie Dupont", "+33 1 23 45 67 89")))]).await;
	assert_eq!((s.logged().await, s.told().await.len()), (vec![], 0), "the first read is the baseline");

	s.walked(&[("en", Some(header("Dupont Plomberie Paris", "+33 1 98 76 54 32")))]).await;
	s.walked(&[("en", Some(header("Dupont Plomberie Paris", "+33 1 98 76 54 32")))]).await;
	let changes = vec![
		Changed {
			field: Field::Name,
			from: json!("Plomberie Dupont"),
			to: json!("Dupont Plomberie Paris"),
		},
		Changed {
			field: Field::Phone,
			from: json!("+33 1 23 45 67 89"),
			to: json!("+33 1 98 76 54 32"),
		},
	];
	assert_eq!(s.logged().await, vec![Event::GoogleChanged { via: Via::Walk, changes }], "read again unchanged, nothing more");
	let told = s.told().await;
	assert_eq!(told.len(), 1);
	assert_eq!((told[0].rule, told[0].tier, &told[0].gmbs), (Rule::GbpChanged, Tier::Important, &vec![s.gmb]));
	assert_eq!(told[0].link.as_deref(), Some(format!("/?gmb={}&tab=log", s.gmb).as_str()));
	assert!(told[0].text.text.contains("Dupont Plomberie Paris"), "{}", told[0].text.text);

	s.walked(&[("fr", Some(header("Plomberie Dupont Paris", "+33 1 98 76 54 32")))]).await;
	assert_eq!(s.logged().await.len(), 1, "another language's page is a new baseline");

	let after = s.panel.profiles_after().await.unwrap();
	let stale = ProfilePage { profiles: vec![], next: after - 1 };
	assert!(s.panel.take_profiles(stale, after, now()).await.is_err(), "a page's next ends it");
}

#[tokio::test]
async fn two_walks_running_without_a_place_tell_it_off_maps() {
	let s = Setup::new().await;
	let here = Some(header("Plomberie Dupont", "+33 1 23 45 67 89"));
	s.walked(&[("en", here.clone()), ("en", None)]).await;
	assert_eq!(s.told().await.len(), 0, "one miss is a page that did not load as well");
	s.walked(&[("en", None), ("en", None)]).await;
	assert_eq!(
		s.logged().await,
		vec![Event::Standing {
			via: Via::Walk,
			from: Some(Standing::Live),
			to: Standing::OffMaps,
		}]
	);
	s.walked(&[("en", here)]).await;
	let told = s.told().await;
	let summary: Vec<(Rule, Tier)> = told.iter().map(|a| (a.rule, a.tier)).collect();
	assert_eq!(
		summary,
		[(Rule::GbpStanding, Tier::Urgent), (Rule::GbpStanding, Tier::Info)],
		"back on Maps is news, not an emergency"
	);
	assert_eq!(s.logged().await.len(), 2, "its header unchanged: no change but its standing");
}

#[tokio::test]
async fn a_walk_showing_it_closed_moves_its_standing() {
	let s = Setup::new().await;
	let open = header("Plomberie Dupont", "+33 1 23 45 67 89");
	let closed = |c| Some(Header { closed: Some(c), ..open.clone() });
	s.walked(&[("fr", Some(open.clone())), ("fr", closed(Closed::Temporarily)), ("fr", closed(Closed::Temporarily))])
		.await;
	s.walked(&[("fr", closed(Closed::Permanently)), ("fr", Some(open.clone()))]).await;
	let moved = |from, to| Event::Standing {
		via: Via::Walk,
		from: Some(from),
		to,
	};
	assert_eq!(
		s.logged().await,
		vec![
			moved(Standing::Live, Standing::ClosedTemporarily),
			moved(Standing::ClosedTemporarily, Standing::ClosedPermanently),
			moved(Standing::ClosedPermanently, Standing::Live),
		],
		"a standing, not a field: nothing logged as changed"
	);
	let summary: Vec<(Rule, Tier)> = s.told().await.iter().map(|a| (a.rule, a.tier)).collect();
	assert_eq!(summary, [(Rule::GbpStanding, Tier::Urgent), (Rule::GbpStanding, Tier::Urgent), (Rule::GbpStanding, Tier::Info)]);
}

#[tokio::test]
async fn a_walk_of_a_gbp_switched_off_is_neither_logged_nor_told() {
	let s = Setup::new().await;
	let open = header("Plomberie Dupont", "+33 1 23 45 67 89");
	s.walked(&[("fr", Some(open.clone()))]).await;
	s.panel.switch_gmbs(s.owner, &[s.gmb], false).await.unwrap().unwrap();
	s.walked(&[(
		"fr",
		Some(Header {
			closed: Some(Closed::Permanently),
			..open
		}),
	)])
	.await;
	assert_eq!((s.logged().await, s.told().await.len()), (vec![], 0));
}

#[tokio::test]
async fn walks_that_never_showed_its_place_tell_it_off_maps_as_its_first_read() {
	let s = Setup::new().await;
	s.walked(&[("fr", None), ("fr", None)]).await;
	assert_eq!(
		s.logged().await,
		vec![Event::Standing {
			via: Via::Walk,
			from: None,
			to: Standing::OffMaps
		}]
	);
	assert_eq!(s.panel.watch_of(s.owner, s.gmb).await.unwrap().unwrap().walk.map(|r| r.standing), Some(Standing::OffMaps));
}

/// The gmail's locations as Google would answer them, or its refusal.
struct Google(Mutex<Result<Vec<Location>, String>>);

impl Profiles for Google {
	async fn locations(&self, grant: Credentials<'_>) -> eyre::Result<Result<Vec<Location>, String>> {
		assert_eq!((grant.client_id, grant.secret, grant.refresh), ("c.apps.googleusercontent.com", "secret", "refresh"));
		Ok(self.0.lock().unwrap().clone())
	}
}

fn location(place: &str, google: &[(Field, &str, &str)], standing: Standing) -> Location {
	Location {
		place_id: place.to_owned(),
		google: google
			.iter()
			.map(|(f, ours, theirs)| {
				(
					*f,
					Held {
						ours: json!(ours),
						google: json!(theirs),
					},
				)
			})
			.collect::<BTreeMap<_, _>>(),
		standing,
	}
}

#[tokio::test]
async fn a_business_profile_read_tells_googles_updates_and_its_standing() {
	let s = Setup::new().await;
	assert_eq!(s.panel.watch_business_due(now()).await.unwrap(), Vec::<i64>::new(), "no grant, nothing to read");
	s.granted().await;
	assert_eq!(s.panel.watch_business_due(now()).await.unwrap(), vec![s.gmail]);

	let updated = location(PLACE, &[(Field::Name, "Plomberie Dupont", "Dupont")], Standing::Suspended);
	let google = Google(Mutex::new(Ok(vec![updated, location("ChIJsomeoneelse", &[], Standing::Live)])));
	s.panel.watch_business(s.gmail, &google, now()).await.unwrap();
	s.panel.watch_business(s.gmail, &google, now() + SignedDuration::from_hours(12)).await.unwrap();
	let changes = vec![Changed {
		field: Field::Name,
		from: json!("Plomberie Dupont"),
		to: json!("Dupont"),
	}];
	assert_eq!(
		s.logged().await,
		vec![
			Event::GoogleChanged { via: Via::Business, changes },
			Event::Standing {
				via: Via::Business,
				from: None,
				to: Standing::Suspended,
			},
		],
		"its first read, then read again as it was: nothing more"
	);
	let summary: Vec<(Rule, Tier)> = s.told().await.iter().map(|a| (a.rule, a.tier)).collect();
	assert_eq!(summary, [(Rule::GbpChanged, Tier::Important), (Rule::GbpStanding, Tier::Urgent)]);
	assert_eq!(
		s.panel.watch_business_due(now() + SignedDuration::from_hours(13)).await.unwrap(),
		Vec::<i64>::new(),
		"read 1 h ago"
	);

	*google.0.lock().unwrap() = Ok(vec![]);
	s.panel.watch_business(s.gmail, &google, now() + SignedDuration::from_hours(24)).await.unwrap();
	assert_eq!(
		s.logged().await.last(),
		Some(&Event::Standing {
			via: Via::Business,
			from: Some(Standing::Suspended),
			to: Standing::Unlisted,
		}),
		"no longer among the gmail's locations"
	);

	*google.0.lock().unwrap() = Err("429 Too Many Requests: Quota exceeded".into());
	let told = s.told().await.len();
	s.panel.watch_business(s.gmail, &google, now() + SignedDuration::from_hours(36)).await.unwrap();
	assert_eq!(s.told().await.len(), told, "a refusal is connection_lost's to tell");
	let watch = s.panel.watch_of(s.owner, s.gmb).await.unwrap().unwrap();
	assert_eq!(watch.business_error.as_deref(), Some("429 Too Many Requests: Quota exceeded"));
}
