//! The switches of the channels alerts go out on. concierge keeps them, one set per person, and shows
//! them for `sa` on the platform's one settings screen: email is its own channel, Telegram and push
//! are declared in the `sa` scope catalog ([`offer`]). The conductor keeps no copy but the last
//! answers, in memory.

use std::{
	collections::HashMap,
	sync::{
		Mutex,
		atomic::{AtomicBool, Ordering},
	},
	time::{Duration, Instant},
};

use sa_contracts::concierge::v1::{
	GetScopeCatalogRequest, GetScopeChannelsRequest, NotificationChannelSpec, PublishScopeCatalogRequest, ScopeCatalog, ScopeChannels, SetScopeChannelRequest,
};
use sa_core::alerts::Method;
use tonic::{
	Code, Status,
	metadata::{Ascii, MetadataValue},
};
use uuid::Uuid;

use super::{Backend, Concierge, ConciergeError, Grpc};

/// The page of the conductor's own alert settings: concierge links to it, on the `sa` cabinet's host.
pub const SETTINGS_PATH: &str = "/user/alerts/settings";

/// How long an answer about a person stands: a switch turned on the platform's screen is heeded this
/// much later at most. A failure stands as long, so a concierge that hangs delays one round of sends.
const STANDS: Duration = Duration::from_secs(30);

/// How often a concierge that does not keep the channels yet is asked again.
const OFFER_EVERY: Duration = Duration::from_secs(60);

/// One channel of a person's. What goes out needs both on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Switch {
	pub method: Method,
	/// Their switch for `sa`.
	pub enabled: bool,
	/// Their switch for the whole account.
	pub account_enabled: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum SwitchError {
	/// concierge predates the switches, the catalog declaring them is not in force yet, or dev sign-in.
	#[error("concierge does not keep the channels of sa yet")]
	NotOffered,
	#[error("not an active member of sa")]
	NotMember,
	#[error(transparent)]
	Concierge(#[from] ConciergeError),
}

/// Declares the channels to concierge, asking again every `OFFER_EVERY` until they are in force or
/// `stop`; until then every channel is on. Nothing under dev sign-in.
pub async fn offer(concierge: Concierge, version: u64, mut stop: tokio::sync::watch::Receiver<bool>) {
	let Backend::Grpc(g) = &concierge.backend else { return };
	let mut waiting = false;
	while !*stop.borrow() {
		match g.offer(version).await {
			Ok(true) => {
				tracing::info!("alerts: their channels' switches are concierge's");
				return;
			}
			Ok(false) if waiting => {}
			Ok(false) => {
				tracing::info!("alerts: this concierge keeps no channel switches yet, every channel is on");
				waiting = true;
			}
			Err(e) => crate::report(&eyre::eyre!(e), "alerts: declaring their channels to concierge"),
		}
		tokio::select! {
			() = tokio::time::sleep(OFFER_EVERY) => {}
			_ = stop.changed() => return,
		}
	}
}

impl Concierge {
	/// The person's switches, asked now.
	pub async fn switches(&self, user: Uuid) -> Result<Vec<Switch>, SwitchError> {
		let g = self.offering()?;
		let answer = g.channels_of(user).await.map_err(ConciergeError::from)?;
		Ok(g.channels.learn(user, answer))
	}

	/// The person's switches as a send asks them: an answer stands for `STANDS`, and the last known one
	/// for as long as concierge gives no other.
	pub async fn standing_switches(&self, user: Uuid) -> Result<Vec<Switch>, SwitchError> {
		let g = self.offering()?;
		if let Some(standing) = g.channels.standing(user) {
			return standing.ok_or_else(|| ConciergeError::Unavailable("no answer a moment ago".to_owned()).into());
		}
		match self.switches(user).await {
			Err(SwitchError::Concierge(e)) => match g.channels.unanswered(user) {
				Some(last) => {
					tracing::warn!(user_id = %user, error = %e, "alerts: a person's switches as last known");
					Ok(last)
				}
				None => Err(e.into()),
			},
			answer => answer,
		}
	}

	/// Turns a channel of the person's on or off, `access` being their own token: concierge takes the
	/// client's word for nobody's switch.
	pub async fn set_switch(&self, user: Uuid, access: &str, method: Method, enabled: bool) -> Result<Vec<Switch>, SwitchError> {
		let g = self.offering()?;
		let mut req = g.credentialed(SetScopeChannelRequest {
			user_id: user.to_string(),
			channel: method.as_ref().to_owned(),
			enabled,
		})?;
		let mut token: MetadataValue<Ascii> = access.parse().map_err(|_| ConciergeError::Failed("an access token that is not a header value".into()))?;
		token.set_sensitive(true);
		req.metadata_mut().insert("x-ev-user-token", token);
		let answer = g.switches.clone().set_scope_channel(req).await.map_err(|s| match s.code() {
			// a catalog that no longer declares it
			Code::InvalidArgument | Code::Unimplemented => SwitchError::NotOffered,
			Code::FailedPrecondition => SwitchError::NotMember,
			_ => SwitchError::Concierge(s.into()),
		})?;
		Ok(g.channels.learn(user, answer.into_inner()))
	}

	fn offering(&self) -> Result<&Grpc, SwitchError> {
		match &self.backend {
			Backend::Grpc(g) if g.channels.offered.load(Ordering::Acquire) => Ok(g),
			Backend::Grpc(_) | Backend::Dev(_) => Err(SwitchError::NotOffered),
		}
	}
}

/// What concierge said of the channels.
#[derive(Default)]
pub(super) struct Channels {
	/// The `sa` catalog in force declares them.
	offered: AtomicBool,
	known: Mutex<HashMap<Uuid, Known>>,
}

struct Known {
	asked: Instant,
	/// The last answer; `None`: none yet.
	switches: Option<Vec<Switch>>,
}

impl Channels {
	fn learn(&self, user: Uuid, answer: ScopeChannels) -> Vec<Switch> {
		let switches: Vec<Switch> = answer
			.channels
			.iter()
			.filter_map(|c| {
				let method = Method::SWITCHED.into_iter().find(|m| m.as_ref() == c.channel)?; // `in_app` is concierge's own inbox
				Some(Switch {
					method,
					enabled: c.enabled,
					account_enabled: c.account_enabled,
				})
			})
			.collect();
		let known = Known {
			asked: Instant::now(),
			switches: Some(switches.clone()),
		};
		self.known.lock().expect("no panic holds it").insert(user, known);
		switches
	}

	/// What stands of the person: `Some(None)`, that concierge did not answer; `None`: it is to be asked.
	fn standing(&self, user: Uuid) -> Option<Option<Vec<Switch>>> {
		let known = self.known.lock().expect("no panic holds it");
		known.get(&user).filter(|k| k.asked.elapsed() < STANDS).map(|k| k.switches.clone())
	}

	/// concierge did not answer: the person's last known switches, if any.
	fn unanswered(&self, user: Uuid) -> Option<Vec<Switch>> {
		let mut known = self.known.lock().expect("no panic holds it");
		let k = known.entry(user).or_insert(Known {
			asked: Instant::now(),
			switches: None,
		});
		k.asked = Instant::now();
		k.switches.clone()
	}
}

impl Grpc {
	/// Whether the channels are in force once this returns; `false`: this concierge knows of none.
	async fn offer(&self, version: u64) -> Result<bool, ConciergeError> {
		// An older concierge takes a catalog and drops its channels without a word, the version spent on it:
		// it is told by the service it lacks. The nil user is nobody's.
		match self.channels_of(Uuid::nil()).await {
			Err(s) if s.code() == Code::Unimplemented => return Ok(false),
			answer => answer?,
		};
		let held = self.scope_catalog().await?;
		if held.notification_channels != declared() || held.notification_settings_path != SETTINGS_PATH {
			let catalog = PublishScopeCatalogRequest {
				version,
				// a publication replaces the whole catalog: what another build put there stays
				approval_kinds: held.approval_kinds,
				notification_topics: held.notification_topics,
				notification_channels: declared(),
				notification_settings_path: SETTINGS_PATH.to_owned(),
			};
			match self.catalogs.clone().publish_scope_catalog(self.credentialed(catalog)?).await {
				Ok(_) => tracing::info!(version, "sa scope catalog published to concierge"),
				Err(s) if s.code() == Code::FailedPrecondition => tracing::warn!(version, why = s.message(), "a newer build's sa scope catalog stands"),
				Err(s) => return Err(s.into()),
			}
		}
		let held = self.scope_catalog().await?;
		let lacking: Vec<String> = declared()
			.into_iter()
			.map(|c| c.channel)
			.filter(|c| !held.notification_channels.iter().any(|h| h.channel == *c))
			.collect();
		if !lacking.is_empty() {
			return Err(ConciergeError::Failed(format!(
				"the sa scope catalog in force (version {}) declares no {}",
				held.version,
				lacking.join(", ")
			)));
		}
		self.channels.offered.store(true, Ordering::Release);
		Ok(true)
	}

	/// The `sa` scope catalog in force; empty before the first.
	async fn scope_catalog(&self) -> Result<ScopeCatalog, ConciergeError> {
		match self.catalogs.clone().get_scope_catalog(self.credentialed(GetScopeCatalogRequest {})?).await {
			Ok(held) => Ok(held.into_inner()),
			Err(s) if s.code() == Code::NotFound => Ok(ScopeCatalog::default()),
			Err(s) => Err(s.into()),
		}
	}

	async fn channels_of(&self, user: Uuid) -> Result<ScopeChannels, Status> {
		let req = self
			.credentialed(GetScopeChannelsRequest { user_id: user.to_string() })
			.map_err(|e| Status::internal(e.to_string()))?;
		Ok(self.switches.clone().get_scope_channels(req).await?.into_inner())
	}
}

/// What the `sa` catalog declares: every channel of the conductor's but email, which is concierge's own.
/// On until switched off: whoever has a destination there chose it.
fn declared() -> Vec<NotificationChannelSpec> {
	[
		("telegram", "Telegram", "Alerts in your Telegram chats, channels and groups"),
		("push", "Browser push", "Alerts in the browsers you turned them on in"),
	]
	.map(|(channel, label, description)| NotificationChannelSpec {
		channel: channel.to_owned(),
		label: label.to_owned(),
		description: description.to_owned(),
		default_enabled: true,
	})
	.into()
}

#[cfg(test)]
mod tests {
	use sa_contracts::concierge::v1::ProductChannel;

	use super::*;

	#[test]
	fn the_last_answer_outlives_a_concierge_that_gives_no_other() {
		let (channels, user) = (Channels::default(), Uuid::from_u128(1));
		assert_eq!(channels.standing(user), None, "never asked");
		assert_eq!(channels.unanswered(user), None);
		assert_eq!(channels.standing(user), Some(None), "not asked again at once");
		let answer = ScopeChannels {
			channels: ["in_app", "telegram", "fax"]
				.map(|channel| ProductChannel {
					channel: channel.to_owned(),
					account_enabled: true,
					..ProductChannel::default()
				})
				.into(),
		};
		let off = vec![Switch {
			method: Method::Telegram,
			enabled: false,
			account_enabled: true,
		}];
		assert_eq!(channels.learn(user, answer), off, "of the conductor's channels alone");
		assert_eq!(channels.unanswered(user), Some(off.clone()));
		assert_eq!(channels.standing(user), Some(Some(off)));
	}
}
