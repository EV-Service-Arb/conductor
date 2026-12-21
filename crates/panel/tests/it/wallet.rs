//! Only an action a person starts draws on their wallet past what is allocated to SA, and they are told
//! it did; anything else spends only what is allocated (docs/spec/wallet.md).

use std::sync::Arc;

use jiff::Timestamp;
use sa_alerts::Rule;
use sa_auth::{PermissionSet, SA_ADMIN};
use sa_core::prices::Usd;
use sa_panel::{
	Panel,
	alerts::Sought,
	import::Export,
	scope::Told,
	testing::{FakeBank, TestDb, panel, priced},
	tokens::{Change, User},
};
use sa_wire::{
	prices::{Item, PhoneTime, Start},
	usage::{UsagePage, Used},
};
use uuid::Uuid;

/// A phone's minute: 20 000 µ$.
const MINUTE: i64 = 20_000;

async fn opened(db: &TestDb, bank: Arc<FakeBank>) -> Panel {
	let p = panel(db).await.with_bank(bank);
	let empty = Export {
		people: vec![],
		gmails: vec![],
		gmbs: vec![],
		ledger: vec![],
		kickbacks: vec![],
	};
	p.import_review_archive(empty).await.unwrap().unwrap();
	priced(&p, &[(Item::Phone(PhoneTime::Running), MINUTE / 1000)]).await;
	p
}

/// Someone whose wallet holds `allocated` for SA and $1 besides.
async fn person(p: &Panel, bank: &FakeBank, allocated: i64, n: i64) -> Uuid {
	let user_id = Uuid::now_v7();
	let user = User {
		user_id,
		email: format!("{user_id}@localhost"),
		name: "Someone".to_owned(),
	};
	p.user_seen(&user, Timestamp::now()).await.unwrap();
	let admin: PermissionSet = SA_ADMIN.members.iter().copied().collect();
	p.alerts_access_seen(user_id, &admin, "someone", Timestamp::now()).await.unwrap();
	let subject = format!("subject-{user_id}");
	p.apply_scope(
		&[Told::Subject {
			user_id,
			auth_subject: subject.clone(),
		}],
		n,
	)
	.await
	.unwrap();
	bank.fund(&subject, allocated);
	user_id
}

fn minute(id: i64, user: Uuid, start: Start) -> Used {
	Used {
		id,
		item: Item::Phone(PhoneTime::Running),
		units: 1,
		at: Timestamp::now(),
		user: Some(user),
		start: Some(start),
	}
}

// r[verify wallet.automated]
#[tokio::test]
async fn a_persons_own_action_draws_past_the_allocation_and_says_so_and_an_automated_one_stops_at_it() {
	let db = TestDb::create().await;
	let bank = Arc::new(FakeBank::default());
	let p = opened(&db, bank.clone()).await;
	let (own, run) = (person(&p, &bank, 10_000, 1).await, person(&p, &bank, 10_000, 2).await);
	let credits = 5_000;
	for u in [own, run] {
		p.change_balance(u, Change::Set { n: credits, note: None }, "admin@localhost", Timestamp::now())
			.await
			.unwrap()
			.unwrap();
	}

	let page = UsagePage {
		used: vec![minute(1, own, Start::Person), minute(2, run, Start::Automation)],
		next: 2,
	};
	p.take_usage("browsers", &[Item::Phone(PhoneTime::Running)].into(), page, 0).await.unwrap();
	p.send_debits().await.unwrap();

	let charged = bank.charged();
	let of = |u: Uuid| charged.iter().find(|(d, _)| d.user == u).unwrap_or_else(|| panic!("{u} charged: {charged:?}"));
	let (d, spilled) = of(own);
	assert_eq!(
		(d.usd_micros, d.by_person, *spilled),
		(MINUTE - credits, true, MINUTE - credits - 10_000),
		"credits first, the allocation, then main"
	);
	let (d, spilled) = of(run);
	assert_eq!(
		(d.usd_micros, d.by_person, *spilled),
		(10_000, false, 0),
		"credits, then the allocation alone: the rest is let go"
	);

	let admin: PermissionSet = SA_ADMIN.members.iter().copied().collect();
	let sought = Sought::default();
	let told = |u| p.alerts_inbox(u, &admin, &sought);
	let said: Vec<_> = told(own).await.unwrap().into_iter().filter(|a| a.rule == Rule::Spilled).map(|a| a.text.text).collect();
	assert_eq!(said, [format!("Nothing left allocated to SA: drew {} from your balance", Usd(MINUTE - credits - 10_000))]);
	assert!(told(run).await.unwrap().iter().all(|a| a.rule != Rule::Spilled));
}
