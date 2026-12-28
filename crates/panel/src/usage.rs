//! What our tools spend on vendors ([`sa_wire::prices::Item`]): done here, told by the queries
//! cache's buyers, or read from each service's usage feed.
//!
//! ```text
//! a Google answer bought ─ kept and counted in one write (queries cache)
//! a map built in a browser, a panorama opened ─ bought first: counted and charged in one write
//! GET <service> usage feed?after=<cursor> ─ a page ─ one write: its rows, each charged to whom it
//!                                                    names, the cursor moved
//! ```
//!
//! **A use is counted and charged before the cursor passes it**, and a page is taken only from
//! where its service's cursor stands.

use std::{
	collections::{BTreeMap, BTreeSet, HashMap},
	sync::{Arc, Mutex},
};

use eyre::WrapErr;
use jiff::Timestamp;
use sa_core::{
	prices::{Rate, Usd},
	usage::Bill,
};
use sa_wire::{
	prices::{Item, MapLoad, ModelTokens, Scope, Spender, Tool, Wallet},
	usage::UsagePage,
};
use uuid::Uuid;

pub use crate::store::usage::{Cost, Day};
use crate::{
	Panel, Refused,
	store::{
		tokens::{self as ledger, Charged},
		usage::{self as db, CONDUCTOR, Use},
	},
	tokens::is_open,
	wallet::{Spend, owing},
};

/// What each person's answers under way on our models may still cost, by person. In memory: an answer ends with its
/// process.
pub(crate) type Promised = Arc<Mutex<HashMap<Uuid, i64>>>;

/// One answer's part of [`Promised`], given back however the answer ends.
#[derive(Debug)]
struct Promise {
	all: Promised,
	user: Uuid,
	usd_micros: i64,
}

impl Promise {
	/// `charged` of it came to be: that much less may still. What their answers under way may still cost.
	fn charged(&mut self, charged: i64) -> i64 {
		let kept = charged.min(self.usd_micros);
		self.usd_micros -= kept;
		let mut all = self.all.lock().expect("never poisoned: no panic while held");
		let left = all.get(&self.user).copied().unwrap_or(0) - kept;
		match left {
			0 => all.remove(&self.user),
			_ => all.insert(self.user, left),
		};
		left
	}
}

impl Drop for Promise {
	fn drop(&mut self) {
		self.charged(self.usd_micros);
	}
}

/// What an answer on our models has run up for its asker.
#[derive(Debug)]
pub struct Tab {
	/// The answer's id: its charges' key.
	answer: String,
	/// What its charges are called.
	label: &'static str,
	rates: BTreeMap<Item, Rate>,
	/// Model tokens × price, in [`Item::per`]ths of a millionth of a dollar.
	owed: i64,
	/// What the rounds since its last charge cost us, in millionths of a dollar: on its next charge.
	cost: i64,
	/// `owed` rounded up: what was charged, and let go past what reached.
	billed: i64,
	/// Millionths of a dollar.
	pub charged: i64,
	/// What it may still cost, kept from the answers beside it until it ends.
	promise: Promise,
}

/// Why no answer of up to `need` runs on ours, the answers beside it included, for one who owes `owed`.
//@codestyle::skip(swappable-args)
fn spent(left: i64, need: i64, owed: i64) -> String {
	let short = match left {
		..=0 => String::new(),
		_ => format!(", and what is asked may cost up to {}", Usd(need)),
	};
	format!(
		"{} left for SA{short}: connect your own Claude or OpenAI and answers cost nothing here, or move money to your SA account{}",
		Usd(left),
		owing(owed)
	)
}

impl Panel {
	/// The user's browser builds a map on `account`'s browser key: bought, or refused before it
	/// loads. What they reach then.
	pub async fn buy_map(&self, by: Spender<MapLoad, Wallet>, account: &str, now: Timestamp) -> eyre::Result<Result<i64, Refused>> {
		let user = by.user().user;
		if self.accounts.get(account).is_none_or(|a| a.provides.browser.is_none()) {
			return Ok(Err(Refused::Invalid(format!("{account:?} is no Google account with a browser key"))));
		}
		let room = self.room(by.user()).await?;
		let mut tx = self.store.begin_write().await?;
		if !is_open(&mut tx).await? {
			return Ok(Err(Refused::Closed));
		}
		let item = Item::from(MapLoad::Map);
		let rate = ledger::rate(&mut tx, item).await?;
		let price = rate.price();
		let spend = Spend {
			at: now,
			label: Charged {
				service: item.tool().to_owned(),
				key: now.to_string(),
				label: Some("The map".to_owned()),
			},
			cost: Some(rate.cost_of(item, 1)),
			of: vec![(item, 1)],
			unshared: false,
		};
		let left = match room.spend(&mut tx, &self.renewal, price, spend).await? {
			Ok(left) => left,
			Err(short) => return Ok(Err(Refused::Unaffordable(short.told(|short| format!("The map: {short}"))))),
		};
		let used = Use {
			at: now,
			item,
			units: 1,
			bill: Bill::Ours,
			account: Some(account.to_owned()),
			source: CONDUCTOR.to_owned(),
			user: Some(user),
			key: None,
		};
		db::record(&mut tx, &used).await?;
		tx.commit().await.wrap_err("committing a map bought")?;
		if price > 0 {
			tracing::info!(user_id = %user, usd_micros = price, "a map bought");
			self.spent();
		}
		Ok(Ok(left))
	}

	//@codestyle::skip(swappable-args)
	/// The tab `by`'s answer `answer`, a `label`, runs up on our models, at the prices in effect now; refused
	/// unless what reaches covers `most`, what each model that may answer uses at most, beside what their answers
	/// under way may cost.
	// a promise, not the purses' turn: an answer takes minutes, and an assistant's own tools buy on that turn
	// r[impl wallet.answers]
	pub async fn model_tab(&self, by: Spender<ModelTokens, Wallet>, answer: &str, label: &'static str, most: &[[(Item, i64); 4]], now: Timestamp) -> eyre::Result<Result<Tab, Refused>> {
		let room = self.room(by.user()).await?;
		let mut tx = self.store.begin_write().await?;
		if !is_open(&mut tx).await? {
			return Ok(Err(Refused::Closed));
		}
		let mut rates = BTreeMap::new();
		for item in ModelTokens::items() {
			rates.insert(item, ledger::rate(&mut tx, item).await?);
		}
		let price = |used: &[(Item, i64); 4]| {
			let owed: i64 = used.iter().map(|(item, units)| rates[item].price() * units).sum();
			let per = used[0].0.per();
			(owed + per - 1).div_euclid(per)
		};
		// free answers too stop at nothing left
		let need = most.iter().map(price).max().unwrap_or(0).max(1);
		let user = by.user().user;
		let reach = room.reach(&mut tx, &self.renewal, now).await?;
		// under the write: an answer ending now gives its promise back only once its charge is committed
		let promise = {
			let mut all = self.promised.lock().expect("never poisoned: no panic while held");
			let need_all = all.get(&user).copied().unwrap_or(0) + need;
			if reach.total() < need_all {
				Err(room.short(&reach, need_all).told(|_| spent(reach.total(), need_all, room.owed)))
			} else {
				all.insert(user, need_all);
				Ok(Promise {
					all: self.promised.clone(),
					user,
					usd_micros: need,
				})
			}
		};
		tx.commit().await.wrap_err("committing a renewal")?;
		let promise = match promise {
			Ok(p) => p,
			Err(unpaid) => return Ok(Err(Refused::Unaffordable(unpaid))),
		};
		Ok(Ok(Tab {
			answer: answer.to_owned(),
			label,
			rates,
			owed: 0,
			cost: 0,
			billed: 0,
			charged: 0,
			promise,
		}))
	}

	/// `model` answered `by`, reading and writing `used`: on our credentials (`tab`),
	/// charged in the same write. Why no further round runs on ours, once nothing reaches past what their
	/// answers under way may still cost.
	pub async fn model_used(&self, by: Spender<ModelTokens, Wallet>, model: &str, used: [(Item, i64); 4], tab: Option<&mut Tab>, now: Timestamp) -> eyre::Result<Option<String>> {
		let room = match tab {
			Some(_) => Some(self.room(by.user()).await?),
			None => None,
		};
		let mut tx = self.store.begin_write().await?;
		for (item, units) in used.into_iter().filter(|(_, n)| *n > 0) {
			let used = Use {
				at: now,
				item,
				units,
				bill: if tab.is_some() { Bill::Ours } else { Bill::Theirs },
				account: None,
				source: CONDUCTOR.to_owned(),
				user: Some(by.user().user),
				key: Some(model.to_owned()),
			};
			db::record(&mut tx, &used).await?;
		}
		let (Some(tab), Some(room)) = (tab, room) else {
			tx.commit().await.wrap_err("committing a model's tokens")?;
			return Ok(None);
		};
		tab.owed += used.iter().map(|(item, units)| tab.rates[item].price() * units).sum::<i64>();
		tab.cost += used.iter().map(|&(item, units)| tab.rates[&item].cost_of(item, units)).sum::<i64>();
		let (of, _) = used[0];
		let per = of.per();
		let due = (tab.owed + per - 1).div_euclid(per) - tab.billed;
		let spend = Spend {
			at: now,
			label: Charged {
				service: of.tool().to_owned(),
				key: tab.answer.clone(),
				label: Some(tab.label.to_owned()),
			},
			cost: Some(tab.cost),
			of: used.into_iter().filter(|(_, n)| *n > 0).collect(),
			unshared: false,
		};
		// a round's cost is known only once it is done: what it costs past reach is let go
		let charge = room.spend_up_to(&mut tx, &self.renewal, due, spend).await?;
		let left = room.reach(&mut tx, &self.renewal, now).await?.total();
		tx.commit().await.wrap_err("committing a model's tokens and their charge")?;
		tab.billed += due;
		tab.charged += charge;
		if charge > 0 {
			tab.cost = 0;
		}
		if charge > 0 {
			tracing::info!(user_id = %by.user().user, usd_micros = charge, "a model's answer charged");
			self.spent();
		}
		let promised = tab.promise.charged(due); // after the commit: never both given back and uncharged
		Ok((left <= 0 || left < promised).then(|| spent(left, promised, room.owed)))
	}

	/// Where `service`'s usage feed is read up to.
	pub async fn usage_after(&self, service: &str) -> eyre::Result<i64> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a usage cursor")?;
		db::cursor(&mut conn, service).await
	}

	/// A page of `service`'s usage feed, asked for after `after`, counted, each use naming whom it
	/// was made for charged to them at its price up to their reach, and the cursor moved, in one
	/// write; a page that does not start at the cursor, names an item another service does, names a
	/// person for a use charged otherwise or none for one charged here, or charges an unpriced item,
	/// fails whole. How many uses were taken.
	pub async fn take_usage(&self, service: &str, items: &BTreeSet<Item>, page: UsagePage, after: i64) -> eyre::Result<usize> {
		let last = page.used.last().map_or(after, |u| u.id);
		eyre::ensure!(page.next == last, "{service} answered next {} for a page ending at {last}", page.next);
		let mut prev = after;
		for u in &page.used {
			eyre::ensure!(u.id > prev, "{service}'s use {} after {prev}: ids ascend past the cursor", u.id);
			eyre::ensure!(u.units > 0, "{service}'s use {} of {} units", u.id, u.units);
			eyre::ensure!(items.contains(&u.item), "{service}'s use {} is of {}, not its", u.id, u.item);
			eyre::ensure!(
				u.user.is_some() == u.start.is_some(),
				"{service}'s use {} names whom it is for without who started it, or the reverse",
				u.id
			);
			eyre::ensure!(
				u.user.is_some() == (u.item.scope() == Scope::Browsers),
				"{service}'s use {} of {} names {:?}: a use is for a person exactly when it is charged as it is taken",
				u.id,
				u.item,
				u.user
			);
			prev = u.id;
		}
		if page.used.is_empty() {
			return Ok(0);
		}
		let mut rooms = BTreeMap::new();
		for u in &page.used {
			let (Some(user), Some(start)) = (u.user, u.start) else { continue };
			let wallet = Wallet { user, start };
			if let std::collections::btree_map::Entry::Vacant(e) = rooms.entry(wallet) {
				e.insert(self.room(wallet).await?);
			}
		}
		let mut tx = self.store.begin_write().await?;
		let mut charged = false;
		for u in &page.used {
			let used = Use {
				at: u.at,
				item: u.item,
				units: u.units,
				bill: Bill::Ours,
				account: None,
				source: service.to_owned(),
				user: u.user,
				key: None,
			};
			db::record(&mut tx, &used).await?;
			let (Some(user), Some(start)) = (u.user, u.start) else { continue };
			let room = &rooms[&Wallet { user, start }];
			let rate = ledger::rate(&mut tx, u.item).await?;
			let per = u.item.per();
			let due = (u.units * rate.price() + per - 1).div_euclid(per);
			let spend = Spend {
				at: u.at,
				label: Charged {
					service: u.item.tool().to_owned(),
					key: format!("{service}:{}", u.id),
					label: Some(format!("{} · {} {}", u.item.title(), u.units, u.item.unit())),
				},
				cost: Some(rate.cost_of(u.item, u.units)),
				of: vec![(u.item, u.units)],
				unshared: false,
			};
			// its cost is known only once it is done: what it costs past reach is let go
			let charge = room.spend_up_to(&mut tx, &self.renewal, due, spend).await?;
			charged |= charge > 0;
			let left = room.reach(&mut tx, &self.renewal, Timestamp::now()).await?.total();
			if matches!(u.item, Item::Phone(_)) && left < rate.price() {
				self.tell_phone_stopped(&mut tx, user, service, u.id, left, Timestamp::now()).await?;
			}
		}
		eyre::ensure!(db::move_cursor(&mut tx, service, after..page.next).await?, "{service}'s usage cursor moved meanwhile");
		tx.commit().await.wrap_err("committing a page of usage")?;
		if charged {
			self.spent();
		}
		Ok(page.used.len())
	}

	/// Every day's usage between `from` and `to`, oldest first.
	pub async fn used(&self, from: Timestamp, to: Timestamp) -> eyre::Result<Vec<Day>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for usage")?;
		db::by_day(&mut conn, from, to).await
	}
}
