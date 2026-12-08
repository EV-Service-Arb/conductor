//! A GMB's switch: its owner's to turn, and what review_archive's snapshot carries.

use std::collections::BTreeSet;

use jiff::Timestamp;
use sa_panel::{
	Refused,
	gmbs::Existing,
	import::Export,
	testing::{TestDb, panel},
	tokens::User,
};
use sa_wire::{gbp::Country, prices::Spender};
use uuid::Uuid;

fn now() -> Timestamp {
	"2026-11-01T12:00:00Z".parse().unwrap()
}

async fn person(p: &sa_panel::Panel, email: &str) -> Uuid {
	let user_id = Uuid::now_v7();
	p.user_seen(
		&User {
			user_id,
			email: email.to_owned(),
			name: email.to_owned(),
		},
		now(),
	)
	.await
	.unwrap();
	user_id
}

async fn snapshot_switch(p: &sa_panel::Panel, gmb: i64) -> bool {
	p.snapshot(now()).await.unwrap().unwrap().gmbs.iter().find(|m| m.id == gmb).unwrap().enabled
}

#[tokio::test]
async fn a_gmb_is_switched_by_its_owner_and_review_archive_is_told() {
	let db = TestDb::create().await;
	let p = panel(&db).await;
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
	let owner = person(&p, "owner@localhost").await;
	let other = person(&p, "other@localhost").await;
	let gmail = p.add_gmail(owner, "a@gmail.com", now()).await.unwrap().unwrap();
	let trade = "gcid:plumber".to_owned();
	let existing = |place: &str, name: &str| Existing {
		gmail_id: gmail.id,
		place: place.to_owned(),
		state: sa_wire::gbp::OnGoogle::Verified,
		name: Some(name.to_owned()),
		country: Some(Country::FR),
		trade: Some(trade.clone()),
	};
	let one = p
		.add_gmb(Some(Spender::new(owner)), existing("ChIJLU7jZClu5kcR4PcOOO6p3I0", "One"), now())
		.await
		.unwrap()
		.unwrap();
	let two = p
		.add_gmb(Some(Spender::new(owner)), existing("ChIJD7fiBh9u5kcRYJSMaMOCCwQ", "Two"), now())
		.await
		.unwrap()
		.unwrap();
	assert!(snapshot_switch(&p, one.id).await, "a GMB starts on");

	p.switch_gmbs(owner, &[one.id, two.id], false).await.unwrap().unwrap();
	assert!(!snapshot_switch(&p, one.id).await);
	assert!(!snapshot_switch(&p, two.id).await);
	let listed = p.gmails(owner).await.unwrap();
	assert!(listed.1.iter().all(|b| !b.enabled), "the owner sees them off");

	p.switch_gmbs(owner, &[two.id], true).await.unwrap().unwrap();
	assert!(!snapshot_switch(&p, one.id).await);
	assert!(snapshot_switch(&p, two.id).await);
	p.switch_gmbs(owner, &[two.id], true).await.unwrap().unwrap();
	assert!(snapshot_switch(&p, two.id).await, "switching on what is on changes nothing");

	assert!(matches!(p.switch_gmbs(other, &[two.id], false).await.unwrap(), Err(Refused::NotFound)), "not theirs");
	assert!(matches!(p.switch_gmbs(owner, &[one.id, 9999], true).await.unwrap(), Err(Refused::NotFound)), "all or nothing");
	assert!(!snapshot_switch(&p, one.id).await, "nothing of a refused switch is taken");

	p.remove_gmb(owner, one.id, now()).await.unwrap().unwrap();
	assert!(
		matches!(p.switch_gmbs(owner, &[one.id], true).await.unwrap(), Err(Refused::NotFound)),
		"a removed GMB is no one's to switch"
	);
}

/// Every GBP's log reads the owner's alone, each row naming its GBP, the GBPs named narrowing it.
#[tokio::test]
async fn the_gbps_logs_are_their_owners_alone() {
	let db = TestDb::create().await;
	let p = panel(&db).await;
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
	let owner = person(&p, "owner@localhost").await;
	let other = person(&p, "other@localhost").await;
	let add = |who: Uuid, gmail: i64, place: &'static str, name: &'static str| {
		let p = &p;
		async move {
			let existing = Existing {
				gmail_id: gmail,
				place: place.to_owned(),
				state: sa_wire::gbp::OnGoogle::Verified,
				name: Some(name.to_owned()),
				country: Some(Country::FR),
				trade: Some("gcid:plumber".to_owned()),
			};
			p.add_gmb(Some(Spender::new(who)), existing, now()).await.unwrap().unwrap()
		}
	};
	let mine = p.add_gmail(owner, "a@gmail.com", now()).await.unwrap().unwrap();
	let theirs = p.add_gmail(other, "b@gmail.com", now()).await.unwrap().unwrap();
	let one = add(owner, mine.id, "ChIJLU7jZClu5kcR4PcOOO6p3I0", "One").await;
	let two = add(owner, mine.id, "ChIJD7fiBh9u5kcRYJSMaMOCCwQ", "Two").await;
	let elsewhere = add(other, theirs.id, "ChIJ5WkNXjZw5kcRxEYGmlxqu3g", "Elsewhere").await;
	p.switch_gmbs(owner, &[one.id, two.id], false).await.unwrap().unwrap();
	p.switch_gmbs(other, &[elsewhere.id], false).await.unwrap().unwrap();

	let gbps = |log: &[sa_panel::gmbs::Logged]| log.iter().filter_map(|l| l.gmb_id).collect::<BTreeSet<_>>();
	let all = p.fleet_log(owner, None, None, &[], now()).await.unwrap();
	assert_eq!(gbps(&all), [one.id, two.id].into(), "every GBP of the owner's, none of another's");
	assert!(all.windows(2).all(|w| w[0].id > w[1].id), "newest first");
	let of_one = p.fleet_log(owner, Some(&[one.id].into()), None, &[], now()).await.unwrap();
	assert_eq!(gbps(&of_one), [one.id].into(), "the GBPs named alone");
	let named_elsewhere = p.fleet_log(owner, Some(&[elsewhere.id].into()), None, &[], now()).await.unwrap();
	assert!(named_elsewhere.is_empty(), "another's GBP named reads nothing of it");
	assert_eq!(gbps(&p.fleet_log(other, None, None, &[], now()).await.unwrap()), [elsewhere.id].into());
}
