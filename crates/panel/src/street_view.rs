//! Street View on an account's browser key: each panorama opened is bought here first, at the
//! admin's price of [`StreetViewLoad::Panorama`], and none past its meter's free ones there.
//!
//! ```text
//! the pegman dropped ─ a panorama there? (free) ─ open(user, account): its meter there not stopped, price set,
//!   within reach (crate::wallet), recorded and charged in one write ─ the panorama opened in the browser
//! ```

use eyre::WrapErr;
use jiff::Timestamp;
use sa_core::usage::Bill;
use sa_places::LatLng;
use sa_wire::prices::{Item, Spender, StreetViewLoad, Wallet};

use crate::{
	Panel, Refused, meters,
	store::{
		tokens::{self as ledger, Charged},
		usage::{self, CONDUCTOR, Use},
	},
	tokens::is_open,
	wallet::Spend,
};

impl Panel {
	/// The user opens a panorama at `at` on `account`'s browser key: bought, or refused before
	/// anything loads. What they reach then.
	pub async fn open_street_view(&self, by: Spender<StreetViewLoad, Wallet>, account: &str, at: LatLng, now: Timestamp) -> eyre::Result<Result<i64, Refused>> {
		let LatLng { lat, lng } = at;
		let user = by.user().user;
		if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lng) {
			return Ok(Err(Refused::Invalid(format!("{lat}, {lng} is no point on Earth"))));
		}
		if self.accounts.get(account).is_none_or(|a| a.provides.browser.is_none()) {
			return Ok(Err(Refused::Invalid(format!("{account:?} is no Google account with a browser key"))));
		}
		let room = self.room(by.user()).await?;
		let mut tx = self.store.begin_write().await?;
		if !is_open(&mut tx).await? {
			return Ok(Err(Refused::Closed));
		}
		let item = Item::from(StreetViewLoad::Panorama);
		let meter = sa_core::meters::of(item).expect("a panorama is on Google's meter");
		if let Some(why) = meters::gauge(&mut tx, account, meter, now).await?.refuses(1) {
			return Ok(Err(Refused::Conflict(why)));
		}
		let rate = ledger::rate(&mut tx, item).await?;
		let price = rate.price();
		let key = format!("{lat:.6},{lng:.6}");
		let spend = Spend {
			at: now,
			label: Charged {
				service: item.tool().to_owned(),
				key: key.clone(),
				label: Some(format!("Street View · {lat:.5}, {lng:.5}")),
			},
			cost: Some(rate.cost_of(item, 1)),
			of: vec![(item, 1)],
			unshared: false,
		};
		let left = match room.spend(&mut tx, &self.renewal, price, spend).await? {
			Ok(left) => left,
			Err(short) => return Ok(Err(Refused::Unaffordable(short.told(|short| format!("Street View: {short}"))))),
		};
		let opened = Use {
			at: now,
			item,
			units: 1,
			bill: Bill::Ours,
			account: Some(account.to_owned()),
			source: CONDUCTOR.to_owned(),
			user: Some(user),
			key: Some(key.clone()),
		};
		usage::record(&mut tx, &opened).await?;
		tx.commit().await.wrap_err("committing a panorama bought")?;
		tracing::info!(user_id = %user, usd_micros = price, "Street View opened");
		if price > 0 {
			self.spent();
		}
		Ok(Ok(left))
	}
}
