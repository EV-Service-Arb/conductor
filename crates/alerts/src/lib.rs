//! Alerts' shared, I/O-free contract: rules and the notes publishing services expose to the
//! conductor.

use std::ops::Index;

use jiff::{SignedDuration, Timestamp};
use sa_auth::Service;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use strum::{AsRefStr, Display, EnumString, VariantArray};
use uuid::Uuid;

/// How long a new lead has waited for its first contact when each `contact_overdue` step is told:
/// step n at `LEAD_STEPS[n - 1]`, `new_lead` itself being step 0. Each person is told from the step
/// they chose: who is told later is who the lead escalates to.
pub const LEAD_STEPS: [SignedDuration; 4] = [
	SignedDuration::from_mins(1),
	SignedDuration::from_mins(3),
	SignedDuration::from_mins(10),
	SignedDuration::from_mins(30),
];

/// A language the hub speaks: a note carries its texts in each.
#[derive(AsRefStr, Clone, Copy, Debug, Deserialize, Display, EnumString, Eq, Hash, JsonSchema, Ord, PartialEq, PartialOrd, Serialize, VariantArray)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum Locale {
	En,
	Ru,
}

/// One thing said in every [`Locale`]: each reader reads it in theirs.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Localized<T> {
	en: T,
	ru: T,
}
impl<T> Localized<T> {
	pub fn of(mut say: impl FnMut(Locale) -> T) -> Self {
		Self {
			en: say(Locale::En),
			ru: say(Locale::Ru),
		}
	}

	pub fn iter(&self) -> impl Iterator<Item = &T> {
		[&self.en, &self.ru].into_iter()
	}
}
impl<T> Index<Locale> for Localized<T> {
	type Output = T;

	fn index(&self, locale: Locale) -> &T {
		match locale {
			Locale::En => &self.en,
			Locale::Ru => &self.ru,
		}
	}
}

/// How much a note matters: what it may interrupt.
#[derive(AsRefStr, Clone, Copy, Debug, Deserialize, EnumString, Eq, Hash, JsonSchema, Ord, PartialEq, PartialOrd, Serialize, VariantArray)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum Tier {
	/// Nice to know.
	Info,
	/// Today, by the person told.
	Important,
	/// Minutes cost money.
	Urgent,
}

#[derive(AsRefStr, Clone, Copy, Debug, Deserialize, Display, EnumString, Eq, Hash, JsonSchema, Ord, PartialEq, PartialOrd, Serialize, VariantArray)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum Rule {
	NewLead,
	ContactOverdue,
	Booked,
	PaymentReceived,
	InvoicePaid,
	/// An invoice cancelled or expired, unpaid.
	InvoiceLost,
	/// A brand's Google Calendar no longer answers: its bookings are not read.
	CalendarLost,
	/// A lead that waited for its first contact was taken: what was told of it is settled.
	LeadTaken,
	/// A job given to its worker, moved, or taken from them: told to that worker.
	Job,
	/// A booked job's worker not on site past its start, or the later time they said.
	JobLate,
	/// A worker at the door found nobody: what becomes of a deposit is an operator's call.
	NoShow,
	ReviewNew,
	ReviewChanged,
	ReviewGone,
	ReviewReappeared,
	ScanFailed,
	/// A case of Google's mail turned to a person.
	GoogleMail,
	/// A gmail's inbox no longer answers.
	ConnectionLost,
	TokensLow,
	BrowserStopped,
	Kickback,
	/// Their own action drew on their wallet past what is allocated to SA.
	Spilled,
	/// The assistant holds a call until the person agrees to it.
	AssistantWaiting,
	/// A key's or an MCP client's call its level holds, for the person to run or refuse.
	CallHeld,
	AccessGranted,
	/// A newer version of a listing a category was taken from.
	ReleaseOut,
	/// What was removed is about to be deleted for good.
	TrashPurge,
	AccessRequested,
	SourceSilent,
	/// A service's feed keeps failing.
	FeedStalled,
	/// A Google account's meter reached its stop, or its guard unlinked its billing.
	MeterHeld,
	/// A scheduled rank scan read its GBP's ATRP worse than the run before, by its schedule's threshold or more.
	RankDrop,
	/// A scheduled rank scan failed, or its schedule stopped.
	RankScanFailed,
	/// What Google shows of a GBP changed since it was read before.
	GbpChanged,
	/// Where a GBP stands with Google moved.
	GbpStanding,
}

impl Rule {
	/// The service whose feed publishes it; `None`: the conductor's own.
	pub const fn feed(self) -> Option<Service> {
		match self {
			Self::NewLead
			| Self::ContactOverdue
			| Self::LeadTaken
			| Self::Job
			| Self::JobLate
			| Self::NoShow
			| Self::Booked
			| Self::PaymentReceived
			| Self::InvoicePaid
			| Self::InvoiceLost
			| Self::CalendarLost => Some(Service::Sites),
			Self::ReviewNew | Self::ReviewChanged | Self::ReviewGone | Self::ReviewReappeared | Self::ScanFailed => Some(Service::ReviewArchive),
			Self::GoogleMail
			| Self::ConnectionLost
			| Self::TokensLow
			| Self::BrowserStopped
			| Self::Kickback
			| Self::Spilled
			| Self::AssistantWaiting
			| Self::CallHeld
			| Self::AccessGranted
			| Self::ReleaseOut
			| Self::TrashPurge
			| Self::AccessRequested
			| Self::SourceSilent
			| Self::FeedStalled
			| Self::MeterHeld
			| Self::RankDrop
			| Self::RankScanFailed
			| Self::GbpChanged
			| Self::GbpStanding => None,
		}
	}

	/// Its notes' tier, where neither the note nor the person says another.
	pub const fn tier(self) -> Tier {
		match self {
			Self::NewLead | Self::ContactOverdue | Self::GbpStanding => Tier::Urgent,
			Self::Booked
			| Self::Job
			| Self::JobLate
			| Self::NoShow
			| Self::InvoiceLost
			| Self::CalendarLost
			| Self::ReviewGone
			| Self::GoogleMail
			| Self::ConnectionLost
			| Self::TokensLow => Tier::Important,
			Self::BrowserStopped
			| Self::AssistantWaiting
			| Self::CallHeld
			| Self::AccessRequested
			| Self::SourceSilent
			| Self::FeedStalled
			| Self::MeterHeld
			| Self::RankDrop
			| Self::RankScanFailed
			| Self::GbpChanged => Tier::Important,
			Self::PaymentReceived
			| Self::LeadTaken
			| Self::InvoicePaid
			| Self::ReviewNew
			| Self::ReviewChanged
			| Self::ReviewReappeared
			| Self::ScanFailed
			| Self::Kickback
			| Self::Spilled
			| Self::AccessGranted
			| Self::ReleaseOut
			| Self::TrashPurge => Tier::Info,
		}
	}
}

/// What pressing a button does: an operation of the note's service, as the user who pressed.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
	/// `op_id(handler)` of the service's table: the conductor resolves it in its catalog.
	pub operation: String,
	/// The operation path's parameters by name.
	pub path: Map<String, Value>,
	pub body: Value,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Button {
	pub id: String,
	pub label: Localized<String>,
	/// What its message says once pressed, before who pressed it.
	pub pressed: Localized<String>,
	pub call: Call,
	pub leaves: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NoteText {
	pub text: String,
	pub entities: Vec<Value>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
	pub seq: i64,
	pub rule: Rule,
	pub event_id: Uuid,
	pub created_at: Timestamp,
	pub text: Localized<NoteText>,
	pub text_pii: Option<Localized<NoteText>>,
	pub skip_user: Option<Uuid>,
	pub buttons: Vec<Button>,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub gmbs: Vec<i64>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub photo: Option<String>,
	/// Its own, where it is not its rule's.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub tier: Option<Tier>,
	/// What opens it in the panel: a path on the conductor's origin.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub link: Option<String>,
	/// The one person a `job` is for: the sub concierge knows them by.
	#[serde(deserialize_with = "Option::deserialize")] // stated, `null` when none: serde takes a missing Option for None
	pub person: Option<Uuid>,
	/// A `contact_overdue`'s step of [`LEAD_STEPS`], from 1.
	#[serde(deserialize_with = "Option::deserialize")]
	pub step: Option<u8>,
	/// Earlier notes of this feed, by their `event_id`, that this one makes moot: their messages close
	/// under this one's first line.
	pub settles: Vec<Uuid>,
}
impl Note {
	/// Its shape, against the feed it came from; its buttons' calls are the conductor's to resolve.
	pub fn check(&self, feed: Service) -> Result<(), InvalidNote> {
		let fail = |reason: String| InvalidNote {
			seq: self.seq,
			rule: self.rule,
			reason,
		};
		if self.seq <= 0 {
			return Err(fail("seq is not positive".into()));
		}
		if self.rule.feed() != Some(feed) {
			return Err(fail(format!("rule belongs to {}, not {feed}", self.rule.feed().map_or("the conductor", Service::as_str))));
		}
		if self.rule.feed() == Some(Service::ReviewArchive) && self.gmbs.is_empty() {
			return Err(fail("GMB-owned rule has no GMBs".into()));
		}
		if let Some(link) = &self.link
			&& !is_local_path(link)
		{
			return Err(fail(format!("link {link:?} is not a path on the conductor's origin")));
		}
		if self.person.is_some() != (self.rule == Rule::Job) {
			return Err(fail("a job, and only a job, names its person".into()));
		}
		match (self.rule, self.step) {
			(Rule::ContactOverdue, Some(step)) if (1..=LEAD_STEPS.len()).contains(&usize::from(step)) => {}
			(Rule::ContactOverdue, step) => return Err(fail(format!("step {step:?} is not one of 1..={}", LEAD_STEPS.len()))),
			(_, Some(_)) => return Err(fail("only contact_overdue has a step".into())),
			(_, None) => {}
		}
		if self.settles.contains(&self.event_id) {
			return Err(fail("a note does not settle itself".into()));
		}
		if self.photo.is_some() && self.rule != Rule::ReviewGone {
			return Err(fail("only review_gone may carry a photo".into()));
		}
		if let Some(photo) = &self.photo {
			if !self.buttons.is_empty() {
				return Err(fail("a note with a photo carries no buttons".into())); // a caption is not edited as a text is
			}
			if !valid_path(photo) {
				return Err(fail(format!("photo path {photo:?} is not an absolute service path")));
			}
			if self.texts().any(|text| text.text.encode_utf16().count() > 1024) {
				return Err(fail("photo caption exceeds 1024 UTF-16 code units".into()));
			}
		}
		for button in &self.buttons {
			if !is_button_id(&button.id) || self.buttons.iter().filter(|other| other.id == button.id).count() != 1 {
				return Err(fail(format!("button id {:?} is not 2-16 of [a-z0-9_], once", button.id)));
			}
			if let Some(missing) = button.leaves.iter().find(|left| !self.buttons.iter().any(|other| other.id == **left)) {
				return Err(fail(format!("button {} leaves {missing:?}, which is not one of the note's", button.id)));
			}
		}
		for text in self.texts() {
			if let Some(entity) = text
				.entities
				.iter()
				.find(|entity| !entity["type"].is_string() || !entity["offset"].is_u64() || !entity["length"].is_u64())
			{
				return Err(fail(format!("{entity} is not a MessageEntity")));
			}
		}
		Ok(())
	}

	fn texts(&self) -> impl Iterator<Item = &NoteText> {
		self.text.iter().chain(self.text_pii.iter().flat_map(Localized::iter))
	}
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NotePage {
	pub notes: Vec<Note>,
	pub next: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error("note {seq} ({rule}): {reason}")]
pub struct InvalidNote {
	pub seq: i64,
	pub rule: Rule,
	pub reason: String,
}

pub fn is_button_id(value: &str) -> bool {
	(2..=16).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

/// A path, with its query if any, on this origin: never another's.
fn is_local_path(path: &str) -> bool {
	path.starts_with('/') && !path.starts_with("//") && path.bytes().all(|byte| byte.is_ascii_graphic() && byte != b'\\')
}

fn valid_path(path: &str) -> bool {
	path.starts_with('/')
		&& !path.starts_with("//")
		&& path.split('/').skip(1).all(|part| !part.is_empty() && part != "." && part != "..")
		&& path.bytes().all(|byte| byte.is_ascii_graphic() && byte != b'?' && byte != b'#' && byte != b'\\')
}

#[cfg(test)]
mod tests {
	use super::*;

	fn note(rule: Rule) -> Note {
		Note {
			seq: 1,
			rule,
			event_id: Uuid::nil(),
			created_at: "2026-01-01T00:00:00Z".parse().unwrap(),
			text: Localized::of(|locale| NoteText {
				text: format!("text {locale}"),
				entities: vec![],
			}),
			text_pii: None,
			skip_user: None,
			buttons: vec![],
			gmbs: vec![],
			photo: None,
			tier: None,
			link: None,
			person: None,
			step: None,
			settles: vec![],
		}
	}

	#[test]
	fn rules_round_trip_and_describe_their_feed() {
		for rule in Rule::VARIANTS {
			assert_eq!(rule.as_ref().parse::<Rule>().unwrap(), *rule);
		}
		assert!("review_low".parse::<Rule>().is_err());
		assert_eq!(Rule::ReviewGone.feed(), Some(Service::ReviewArchive));
		assert_eq!(Rule::SourceSilent.feed(), None);
	}

	#[test]
	fn note_validation_binds_a_note_to_its_feed_and_audience() {
		let mut review = note(Rule::ReviewGone);
		assert_eq!(review.check(Service::ReviewArchive).unwrap_err().reason, "GMB-owned rule has no GMBs");
		review.gmbs.push(7);
		assert!(review.check(Service::ReviewArchive).is_ok());
		assert_eq!(review.check(Service::Sites).unwrap_err().reason, "rule belongs to review_archive, not sites");

		let mut sites = note(Rule::NewLead);
		sites.gmbs.push(7);
		sites.link = Some("/sites/leads/aquafix/l-1?tab=log".into());
		assert!(sites.check(Service::Sites).is_ok());
		for elsewhere in ["https://evil.example", "//evil.example", "/\\evil.example", "/a b"] {
			sites.link = Some(elsewhere.into());
			assert!(sites.check(Service::Sites).is_err(), "{elsewhere}");
		}
	}

	#[test]
	fn a_note_states_its_person_step_and_settles() {
		let wire = serde_json::to_value(note(Rule::NewLead)).unwrap();
		assert!(serde_json::from_value::<Note>(wire.clone()).is_ok());
		for field in ["person", "step", "settles"] {
			let mut missing = wire.clone();
			missing.as_object_mut().unwrap().remove(field);
			assert!(serde_json::from_value::<Note>(missing).is_err(), "{field} missing");
		}
	}

	#[test]
	fn a_note_missing_a_locale_is_refused() {
		let wire = serde_json::to_value(note(Rule::NewLead)).unwrap();
		assert_eq!(wire["text"]["ru"]["text"], "text ru");
		let mut missing = wire.clone();
		missing["text"].as_object_mut().unwrap().remove("ru");
		assert!(serde_json::from_value::<Note>(missing).is_err());
		let mut unspoken = wire;
		unspoken["text"]["de"] = unspoken["text"]["en"].clone();
		assert!(serde_json::from_value::<Note>(unspoken).is_err());
	}

	#[test]
	fn a_job_names_its_worker_and_a_wait_its_step() {
		let mut job = note(Rule::Job);
		assert_eq!(job.check(Service::Sites).unwrap_err().reason, "a job, and only a job, names its person");
		job.person = Some(Uuid::nil());
		assert!(job.check(Service::Sites).is_ok());
		let mut lead = note(Rule::NewLead);
		lead.person = Some(Uuid::nil());
		assert!(lead.check(Service::Sites).is_err());

		let mut waiting = note(Rule::ContactOverdue);
		for (step, ok) in [(None, false), (Some(0), false), (Some(1), true), (Some(4), true), (Some(5), false)] {
			waiting.step = step;
			assert_eq!(waiting.check(Service::Sites).is_ok(), ok, "{step:?}");
		}
		lead.person = None;
		lead.step = Some(1);
		assert_eq!(lead.check(Service::Sites).unwrap_err().reason, "only contact_overdue has a step");
		let mut taken = note(Rule::LeadTaken);
		taken.event_id = Uuid::from_u128(1);
		taken.settles = vec![Uuid::from_u128(1)];
		assert!(taken.check(Service::Sites).is_err());
		taken.settles = vec![Uuid::from_u128(2)];
		assert!(taken.check(Service::Sites).is_ok());
	}

	#[test]
	fn photos_are_review_gone_captions() {
		let mut review = note(Rule::ReviewGone);
		review.gmbs.push(7);
		review.photo = Some("/api/conductor/captures/abc.png".into());
		assert!(review.check(Service::ReviewArchive).is_ok());
		review.text = Localized::of(|locale| NoteText {
			text: if locale == Locale::Ru { "x".repeat(1025) } else { "x".into() },
			entities: vec![],
		});
		assert_eq!(review.check(Service::ReviewArchive).unwrap_err().reason, "photo caption exceeds 1024 UTF-16 code units");
	}
}
