//! A call a bearer's level holds (docs/ARCHITECTURE.md, Held calls): told its person, who runs or refuses it where
//! they read their alerts; the same request, sent again by the same bearer with its id, then runs once.

use eyre::WrapErr;
use jiff::{SignedDuration, Timestamp};
use sa_alerts::{Button, Call, Locale, Localized, Rule};
use sa_core::{
	notify::{MAX_NAME, Rendered, one_line},
	prices::Usd,
};
use sa_wire::prices::Units;
use uuid::Uuid;

use crate::{
	Panel,
	alerts::{Telling, derived_event_id},
	store::held as db,
};

const RUN: &str = "run_held_call";
const REFUSE: &str = "refuse_held_call";

/// How long a held call waits for its person, and then for its bearer.
const WAITS: SignedDuration = SignedDuration::from_hours(1);

/// A request a bearer's level held.
pub struct Hold<'a> {
	/// Whose account it acts in.
	pub user: Uuid,
	/// The API key's id, or the MCP grant's.
	pub bearer: Uuid,
	/// Its method, path and query, and body, hashed.
	pub binding: [u8; 32],
	/// What it does, as its person reads it.
	pub what: &'a str,
	/// What it buys at most.
	pub quote: Option<&'a Units>,
}

/// What a held call's id makes of the request it comes with.
#[derive(Debug, Eq, PartialEq)]
pub enum Confirmed {
	/// Its person ran it: it runs, this once.
	Runs,
	/// Until when it waits for its person.
	Waiting(Timestamp),
	Refused,
	/// Why it is no call of this request's to run.
	Unusable(&'static str),
}

impl Panel {
	/// The call `h` held, and until when: told its person in the same write, or the one still waiting for the same request.
	pub async fn hold_call(&self, h: &Hold<'_>, now: Timestamp) -> eyre::Result<(Uuid, Timestamp)> {
		let bought = match h.quote {
			None => String::new(),
			Some(units) => {
				let rates = {
					let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a held call's rates")?;
					crate::store::tokens::rates(&mut conn).await?
				};
				let each = units
					.iter()
					.map(|(item, n)| format!("{n} {} of {}", item.unit(), item.tool_title()))
					.collect::<Vec<_>>()
					.join(", ");
				match units.iter().map(|(item, n)| rates.get(item).map(|r| r.charged(*item, *n))).sum::<Option<i64>>() {
					Some(usd) => format!("\nIt buys at most {each}: {}.", Usd(usd)),
					None => format!("\nIt buys at most {each}."), // an item not sold has no price; the call is refused when it runs
				}
			}
		};
		let mut tx = self.store.begin_write().await?;
		if let Some(pending) = db::pending(&mut tx, h, now).await? {
			return Ok(pending);
		}
		let id = Uuid::now_v7();
		let until = now + WAITS;
		db::insert(&mut tx, id, h, now, until).await?;
		let (name, tail) = db::named(&mut tx, h.bearer).await?;
		let mut said = Rendered::default();
		said.push(&format!("{} ·{tail} asks to run, until {} UTC:\n", one_line(&name, MAX_NAME), until.strftime("%Y-%m-%d %H:%M")));
		said.code(h.what);
		said.push(&bought);
		let telling = Telling {
			person: Some(h.user),
			buttons: vec![button(id, true), button(id, false)],
			..Telling::new(Rule::CallHeld, derived_event_id(&["call_held", &id.to_string()]), now, Localized::of(|_| said.clone()))
		};
		self.tell(&mut tx, &telling, now).await?;
		tx.commit().await.wrap_err("committing a held call")?;
		Ok((id, until))
	}

	/// What call `id` makes of `h`, the request it comes with; it runs once.
	pub async fn confirm_call(&self, id: Uuid, h: &Hold<'_>, now: Timestamp) -> eyre::Result<Confirmed> {
		let mut tx = self.store.begin_write().await?;
		if db::admit(&mut tx, id, h, now).await? {
			tx.commit().await.wrap_err("committing a held call run")?;
			return Ok(Confirmed::Runs);
		}
		let Some(held) = db::of(&mut tx, id).await? else {
			return Ok(Confirmed::Unusable("no call was held under it"));
		};
		Ok(match held.run {
			_ if (held.user_id, held.bearer, &held.binding[..]) != (h.user, h.bearer, &h.binding[..]) => Confirmed::Unusable("it was held for another request"),
			_ if held.used => Confirmed::Unusable("it ran once already"),
			_ if held.expires_at <= now => Confirmed::Unusable("it expired"),
			Some(false) => Confirmed::Refused,
			None => Confirmed::Waiting(held.expires_at),
			Some(true) => unreachable!("admitted above"),
		})
	}

	/// A held call's button pressed by `by` in `owner`'s alerts: a status, as [`crate::alerts::Hub::press`] reads it.
	pub async fn decide_call(&self, owner: Uuid, by: Uuid, call: &Call, now: Timestamp) -> eyre::Result<u16> {
		let run = match call.operation.as_str() {
			RUN => true,
			REFUSE => false,
			other => eyre::bail!("{other} is no operation of a held call's"),
		};
		let id: Uuid = call
			.path
			.get("id")
			.and_then(serde_json::Value::as_str)
			.ok_or_else(|| eyre::eyre!("a button names no held call"))?
			.parse()?;
		if by != owner {
			return Ok(403); // what runs in their account is the person's own word, never an actor's
		}
		let mut tx = self.store.begin_write().await?;
		if db::decide(&mut tx, id, owner, run, now).await? {
			tx.commit().await.wrap_err("committing a held call decided")?;
			return Ok(201);
		}
		Ok(match db::of(&mut tx, id).await? {
			Some(held) if held.user_id == owner && held.run.is_some() => 409,
			_ => 404, // not theirs, or expired undecided
		})
	}
}

fn button(id: Uuid, run: bool) -> Button {
	let said = |locale| match (locale, run) {
		(Locale::Ru, true) => ("Выполнить", "Выполнено по согласию"),
		(Locale::Ru, false) => ("Отказать", "Отказано"),
		(Locale::En, true) => ("Run", "Agreed"),
		(Locale::En, false) => ("Refuse", "Refused"),
	};
	Button {
		id: if run { "run" } else { "refuse" }.to_owned(),
		label: Localized::of(|locale| said(locale).0.to_owned()),
		pressed: Localized::of(|locale| said(locale).1.to_owned()),
		call: Call {
			operation: if run { RUN } else { REFUSE }.to_owned(),
			path: [("id".to_owned(), id.to_string().into())].into_iter().collect(),
			body: serde_json::Value::Null,
		},
		leaves: Vec::new(),
	}
}
