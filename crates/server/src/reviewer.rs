//! The directory reviewer's account (docs/ARCHITECTURE.md, Agents over MCP): an account that signed
//! in once, given what every tool can be tried on without touching anyone's real GBPs: a gmail, two
//! draft GBPs (no place, so review_archive never walks them), a category, and tokens to spend.

use jiff::Timestamp;
use sa_core::gbp::State;
use sa_panel::{Panel, gmbs::Unplaced, store::gmbs::Spot, tokens::Change};
use sa_places::LatLng;
use sa_wire::gbp::Country;
use uuid::Uuid;

const TRADE: &str = "gcid:plumber";
const COUNTRY: Country = Country::FR;

/// Seeds `owner`'s account and adds `tokens` to it; refused for an account that holds a gmail already.
pub async fn seed(panel: &Panel, owner: Uuid, tokens: i64, now: Timestamp) -> eyre::Result<()> {
	eyre::ensure!(panel.gmails(owner).await?.0.is_empty(), "{owner} holds gmails already: a review account is seeded once, empty");
	let gmail = panel.add_gmail(owner, "review.demo@service-arb.invalid", now).await??;
	for (name, lat, lng) in [("Plomberie Démo — Lyon 3e", 45.7597, 4.8422), ("Plomberie Démo — Villeurbanne", 45.7719, 4.8902)] {
		let draft = Unplaced {
			name: name.to_owned(),
			trade: TRADE.to_owned(),
			state: State::Draft,
			gmail_id: Some(gmail.id),
			country: Some(COUNTRY),
			at: None,
			spots: vec![Spot {
				at: LatLng { lat, lng },
				label: None,
				note: None,
			}],
			note: None,
		};
		panel.create_gmb(owner, draft, now).await??;
	}
	let key = sa_panel::categories::Key::try_new(owner, TRADE, COUNTRY)?;
	panel.apply(key, sa_panel::categories::Body::empty(key), None, now).await??;
	panel
		.change_balance(
			owner,
			Change::Add {
				n: tokens,
				note: Some("the directory's review".to_owned()),
			},
			"seed-review",
			now,
		)
		.await??;
	tracing::info!(%owner, gmail = gmail.id, tokens, "review account seeded");
	Ok(())
}
