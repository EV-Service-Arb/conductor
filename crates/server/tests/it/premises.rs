//! A premises is its owner's: nobody else reads, changes or deletes it, and an import run again adds
//! nothing.

use jiff::Timestamp;
use sa_panel::{
	Refused,
	premises::Spec,
	store::users::User,
	testing::{TestDb, panel},
};
use sa_places::LatLng;
use uuid::Uuid;

fn vifnet() -> Spec {
	Spec {
		name: "VifNet".to_owned(),
		at: LatLng { lat: 45.77616, lng: 3.06373 },
		note: None,
	}
}

#[tokio::test]
async fn a_premises_is_its_owners_and_an_import_adds_it_once() {
	let db = TestDb::create().await;
	let p = panel(&db).await;
	let now = Timestamp::now();
	let [owner, other] = [Uuid::now_v7(), Uuid::now_v7()];
	for (user, email) in [(owner, "owner@localhost"), (other, "other@localhost")] {
		p.user_seen(
			&User {
				user_id: user,
				email: email.to_owned(),
				name: email.to_owned(),
			},
			now,
		)
		.await
		.unwrap();
	}

	assert_eq!(p.import_premises(owner, vec![vifnet(), vifnet()], now).await.unwrap().unwrap(), 1, "the same name and point once");
	assert_eq!(p.import_premises(owner, vec![vifnet()], now).await.unwrap().unwrap(), 0, "run again, it adds nothing");
	let [held] = p.premises(owner).await.unwrap().try_into().unwrap();
	assert!(p.premises(other).await.unwrap().is_empty());

	let renamed = Spec {
		name: "Theirs".to_owned(),
		..vifnet()
	};
	assert!(matches!(p.set_premises(other, held.id, renamed).await.unwrap(), Err(Refused::NotFound)));
	assert!(matches!(p.delete_premises(other, held.id).await.unwrap(), Err(Refused::NotFound)));
	assert_eq!(p.premises(owner).await.unwrap(), std::slice::from_ref(&held), "untouched by another");

	let blank = Spec { name: "  ".to_owned(), ..vifnet() };
	assert!(matches!(p.add_premises(owner, blank, now).await.unwrap(), Err(Refused::Invalid(_))));
	p.delete_premises(owner, held.id).await.unwrap().unwrap();
	assert!(p.premises(owner).await.unwrap().is_empty());
}
