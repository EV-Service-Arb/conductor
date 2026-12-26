//! Whoever starts it, a spend draws on credits and the person's SA account, never on their main balance
//! (docs/spec/wallet.md). What fails to deliver comes back where it was taken from.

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
	prices::{Item, PhoneTime, Start, WalkStep},
	tokens::{Charge, ChargePage},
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
	priced(&p, &[(Item::Phone(PhoneTime::Running), MINUTE.div_euclid(1000))]).await;
	p
}

/// Someone whose SA account holds `allocated`.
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

// r[verify wallet.own_account]
#[tokio::test]
async fn whoever_starts_it_a_spend_stops_at_the_sa_account() {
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

	let mut charged: Vec<_> = bank.charged().into_iter().map(|d| (d.user, d.usd_micros, d.by_person)).collect();
	let mut expected = [(own, 10_000, true), (run, 10_000, false)];
	charged.sort();
	expected.sort();
	assert_eq!(charged, expected, "credits, then the SA account alone: the rest is let go");
	assert_eq!(spills_told(&p, own).await, Vec::<String>::new());
}

#[tokio::test]
async fn a_debit_charged_when_sa_still_drew_on_main_says_so_once_answered() {
	let db = TestDb::create().await;
	let bank = Arc::new(FakeBank::default());
	let p = opened(&db, bank.clone()).await;
	let who = person(&p, &bank, MINUTE, 1).await;
	p.change_balance(who, Change::Set { n: 0, note: None }, "admin@localhost", Timestamp::now())
		.await
		.unwrap()
		.unwrap();
	let page = UsagePage {
		used: vec![minute(1, who, Start::Person)],
		next: 1,
	};
	p.take_usage("browsers", &[Item::Phone(PhoneTime::Running)].into(), page, 0).await.unwrap();

	bank.charged_before(5_000);
	p.send_debits().await.unwrap();
	assert_eq!(spills_told(&p, who).await, [format!("Nothing left allocated to SA: drew {} from your balance", Usd(5_000))]);
}

/// What `who` was told of draws on their main balance.
async fn spills_told(p: &Panel, who: Uuid) -> Vec<String> {
	let admin: PermissionSet = SA_ADMIN.members.iter().copied().collect();
	let told = p.alerts_inbox(who, &admin, &Sought::default(), sa_alerts::Locale::En).await.unwrap();
	told.into_iter().filter(|a| a.rule == Rule::Spilled).map(|a| a.text.text).collect()
}

#[tokio::test]
async fn what_fails_to_deliver_comes_back_its_credits_as_a_kick_back_its_debit_refunded_by_banking() {
	let db = TestDb::create().await;
	let bank = Arc::new(FakeBank::default());
	let p = opened(&db, bank.clone()).await;
	let open = 7_000_i64;
	priced(&p, &[(WalkStep::Open.into(), open.div_euclid(1000))]).await;
	let who = person(&p, &bank, 10_000, 1).await;
	let credits = 2_000;
	p.change_balance(who, Change::Set { n: credits, note: None }, "admin@localhost", Timestamp::now())
		.await
		.unwrap()
		.unwrap();

	let failed = Charge {
		id: 1,
		key: "run:1".to_owned(),
		payers: vec![who],
		used: [(Item::from(WalkStep::Open), 1)].into(),
		kick_back: true,
		label: "Plomberie Dupont".to_owned(),
		at: Timestamp::now(),
	};
	p.take_charges(ChargePage { charges: vec![failed], next: 1 }, 0, Timestamp::now()).await.unwrap();
	p.send_debits().await.unwrap();
	p.send_refunds().await.unwrap();
	p.send_refunds().await.unwrap();

	let refunded: Vec<_> = bank.refunded().into_iter().map(|d| (d.user, d.usd_micros)).collect();
	assert_eq!(refunded, [(who, open - credits)], "the debit, once");
	let admin: PermissionSet = SA_ADMIN.members.iter().copied().collect();
	let said: Vec<_> = p
		.alerts_inbox(who, &admin, &Sought::default(), sa_alerts::Locale::En)
		.await
		.unwrap()
		.into_iter()
		.filter(|a| a.rule == Rule::Kickback)
		.map(|a| a.text.text)
		.collect();
	assert_eq!(said, [format!("{} of credits back: a walk failed\nPlomberie Dupont", Usd(credits))]);
}
