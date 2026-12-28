//! concierge over gRPC: the calls a relying party makes (spec §4). Redeeming a code, rotating
//! a refresh token and publishing the `sa` catalog authenticate with the panel's client
//! secret; `GetMe` with the user's access token, the only RPC that token opens; the scope's
//! streams ([`follow`]) and its alert channels ([`channels`]) with the client credential in the metadata.
//!
//! In development there may be no concierge at all: [`Concierge::dev`] answers the sign-in's
//! three calls for made-up users (`PANEL_DEV_SIGN_IN`, refused outside development and off
//! loopback by the settings), so the sign-in, the sessions and the gate run as they would.

use std::{sync::Arc, time::Duration};

use eyre::WrapErr as _;
use jiff::{SignedDuration, Timestamp};
use sa_auth::{Catalog, PermissionSet};
use sa_contracts::concierge::v1::{
	CatalogAlias, ClientTokenResponse, ExchangeCodeRequest, GetMeRequest, PublishCatalogRequest, PullScopeEventsRequest, PullUserLifecycleRequest, RefreshClientTokenRequest, UserProfile,
	auth_service_client::AuthServiceClient, scope_catalog_service_client::ScopeCatalogServiceClient, scope_channel_service_client::ScopeChannelServiceClient, scope_event,
	scope_events_client::ScopeEventsClient, user_directory_client::UserDirectoryClient, user_events_client::UserEventsClient, user_lifecycle_event,
};
use sa_panel::{
	Panel,
	scope::{Change, Lifecycle, Stream, Told},
	session::{RefreshError, Refresher, Tokens, random_token},
};
use sha2::{Digest, Sha256};
use tonic::{
	Code, Request, Status,
	metadata::MetadataValue,
	transport::{Channel, Endpoint},
};
use uuid::Uuid;
use zeroize::Zeroizing;

pub mod channels;

/// The panel's client id at concierge.
pub const CLIENT_ID: &str = "sa";

/// The code `/auth/login` hands straight to the callback under [`Concierge::dev`]: there is no
/// concierge to issue one. Any other code is refused, as concierge would refuse it.
pub const DEV_CODE: &str = "dev-sign-in";

/// How long a call to concierge may take, connecting included.
const CALL_TIMEOUT: Duration = Duration::from_secs(5);

/// A page of a concierge stream: the server caps it lower when it likes.
const PAGE: u32 = 500;

/// How often the streams are asked again once caught up: a permission revoked at concierge, a
/// suspension, reaches a grant's caller this much later at most.
const FOLLOW_EVERY: Duration = Duration::from_secs(5);

/// What a failed call to concierge means to the panel.
#[derive(Debug, thiserror::Error)]
pub enum ConciergeError {
	/// concierge answered no: UNAUTHENTICATED or PERMISSION_DENIED.
	#[error("concierge refused: {0:?}")]
	Refused(Code),
	/// concierge could not be reached, or did not answer in time.
	#[error("concierge is unavailable: {0}")]
	Unavailable(String),
	/// Anything else: a bug on one side or the other.
	#[error("concierge failed: {0}")]
	Failed(String),
}

impl From<Status> for ConciergeError {
	fn from(s: Status) -> Self {
		match s.code() {
			Code::Unauthenticated | Code::PermissionDenied => Self::Refused(s.code()),
			Code::Unavailable | Code::DeadlineExceeded | Code::Cancelled => Self::Unavailable(s.message().to_owned()),
			_ => Self::Failed(format!("{:?}: {}", s.code(), s.message())),
		}
	}
}

/// The signed-in user as concierge tells it (`GetMe`), what the panel needs of it.
#[derive(Clone, Debug)]
pub struct Me {
	pub user_id: Uuid,
	pub email: String,
	pub email_verified: bool,
	pub preferred_name: String,
	/// What the user may do in the panel: concrete `sa` permissions.
	pub permissions: PermissionSet,
}

impl TryFrom<UserProfile> for Me {
	type Error = ConciergeError;

	fn try_from(p: UserProfile) -> Result<Self, ConciergeError> {
		if let Some(stray) = p.permissions.iter().find(|perm| !perm.starts_with("sa:")) {
			return Err(ConciergeError::Failed(format!("GetMe answered `{stray}`, outside the sa namespace")));
		}
		Ok(Self {
			user_id: Uuid::parse_str(&p.user_id).map_err(|_| ConciergeError::Failed("GetMe answered a user id that is not a UUID".into()))?,
			email: p.email,
			email_verified: p.email_verified,
			preferred_name: p.preferred_name,
			permissions: p.permissions.into_iter().collect(),
		})
	}
}

/// A token pair and whose it is.
pub struct Issued {
	pub user_id: Uuid,
	pub tokens: Tokens,
}

#[derive(Clone)]
pub struct Concierge {
	backend: Backend,
}
impl Concierge {
	/// Connects on first use, so the panel starts (and serves ingest) while concierge is down.
	pub fn try_new(grpc_addr: &str, client_secret: Zeroizing<String>) -> eyre::Result<Self> {
		let channel = Endpoint::from_shared(grpc_addr.to_owned())
			.map_err(|e| eyre::eyre!("CONCIERGE_GRPC_ADDR {grpc_addr:?}: {e}"))?
			.connect_timeout(CALL_TIMEOUT)
			.timeout(CALL_TIMEOUT)
			.connect_lazy();
		Ok(Self {
			backend: Backend::Grpc(Arc::new(Grpc {
				auth: AuthServiceClient::new(channel.clone()),
				directory: UserDirectoryClient::new(channel.clone()),
				scope: ScopeEventsClient::new(channel.clone()),
				lifecycle: UserEventsClient::new(channel.clone()),
				catalogs: ScopeCatalogServiceClient::new(channel.clone()),
				switches: ScopeChannelServiceClient::new(channel),
				secret: client_secret,
				channels: channels::Channels::default(),
			})),
		})
	}

	/// No concierge: a sign-in is `who`, unless it asks for another email ([`Self::dev_as`]).
	/// Development only — the settings refuse `PANEL_DEV_SIGN_IN` in any other profile and on
	/// any origin but loopback.
	pub fn dev(who: DevIdentity) -> Self {
		Self {
			backend: Backend::Dev(Arc::new(who)),
		}
	}

	/// This dev sign-in for another user, holding the same permissions.
	pub fn dev_as(&self, user_id: Uuid, email: String) -> Self {
		let Backend::Dev(who) = &self.backend else {
			panic!("`/auth/login` takes `as` only under dev sign-in");
		};
		Self::dev(DevIdentity {
			user_id,
			email,
			permissions: who.permissions.clone(),
		})
	}

	/// Whether this is [`Concierge::dev`]: `/auth/login` then skips the trip to concierge.
	pub fn is_dev(&self) -> bool {
		matches!(self.backend, Backend::Dev(_))
	}

	pub async fn exchange_code(&self, CodeExchange { code, redirect_uri, verifier }: CodeExchange<'_>) -> Result<Issued, ConciergeError> {
		let (auth, secret) = match &self.backend {
			Backend::Grpc(g) => (&g.auth, &g.secret),
			Backend::Dev(who) => {
				if code != DEV_CODE {
					return Err(ConciergeError::Refused(Code::Unauthenticated));
				}
				return Ok(Issued {
					user_id: who.user_id,
					tokens: who.tokens()?,
				});
			}
		};
		let answer = auth
			.clone()
			.exchange_code(ExchangeCodeRequest {
				client_id: CLIENT_ID.to_owned(),
				client_secret: secret.to_string(),
				code: code.to_owned(),
				redirect_uri: redirect_uri.to_owned(),
				code_verifier: verifier.to_owned(),
			})
			.await?
			.into_inner();
		issued(answer)
	}

	/// Tells concierge what the `sa` namespace defines. Refused when the catalog is older than
	/// the one it holds, or the same version with other content.
	pub async fn publish_catalog(&self, catalog: &Catalog) -> Result<(), ConciergeError> {
		let Backend::Grpc(g) = &self.backend else {
			unreachable!("dev sign-in has no concierge to publish to; serve does not ask it");
		};
		let aliases = catalog
			.aliases
			.iter()
			.map(|(name, members)| CatalogAlias {
				name: name.clone(),
				members: members.iter().cloned().collect(),
				delegates: catalog.delegations.get(name).map(|d| d.iter().cloned().collect()).unwrap_or_default(), // only aliases that delegate are in `delegations`
			})
			.collect();
		g.auth
			.clone()
			.publish_catalog(PublishCatalogRequest {
				client_id: CLIENT_ID.to_owned(),
				client_secret: g.secret.to_string(),
				version: catalog.version,
				permissions: catalog.permissions.iter().cloned().collect(),
				aliases,
			})
			.await?;
		Ok(())
	}

	/// The user behind an access token.
	pub async fn me(&self, access: &str) -> Result<Me, ConciergeError> {
		let directory = match &self.backend {
			Backend::Grpc(g) => &g.directory,
			Backend::Dev(who) => return who.of_token(access).map(|w| w.me()).ok_or(ConciergeError::Refused(Code::Unauthenticated)),
		};
		let mut req = Request::new(GetMeRequest {});
		let bearer: MetadataValue<_> = format!("Bearer {access}")
			.parse()
			.map_err(|_| ConciergeError::Failed("an access token that is not a header value".into()))?;
		req.metadata_mut().insert("authorization", bearer);
		directory.clone().get_me(req).await?.into_inner().try_into()
	}
}

/// The code the browser brought back, with the verifier of the challenge sent to authorize.
pub struct CodeExchange<'a> {
	pub code: &'a str,
	pub redirect_uri: &'a str,
	pub verifier: &'a str,
}

/// Whom [`Concierge::dev`] signs in.
#[derive(Clone, Debug)]
pub struct DevIdentity {
	pub user_id: Uuid,
	pub permissions: PermissionSet,
	pub email: String,
}
impl DevIdentity {
	/// The user of `email` in a database that has none yet: named by it, so a local database keeps
	/// one user per dev identity across restarts.
	pub fn named(email: &str) -> Uuid {
		let digest = Sha256::digest(format!("sa-panel/dev-sign-in/{email}"));
		uuid::Builder::from_custom_bytes(digest[..16].try_into().expect("SHA-256 is 32 bytes")).into_uuid()
	}

	/// The database's user of `email` when it has one (a copy of prod's), else [`Self::named`].
	pub async fn user_of(panel: &Panel, email: &str) -> eyre::Result<Uuid> {
		let mut conn = panel.store().pool().acquire().await.wrap_err("a connection to find the dev user")?;
		match sa_panel::store::users::by_email(&mut conn, email).await?.as_slice() {
			[] => Ok(Self::named(email)),
			[one] => Ok(*one),
			many => eyre::bail!("{} users are {email}: dev sign-in cannot be all of them", many.len()),
		}
	}

	fn me(&self) -> Me {
		Me {
			user_id: self.user_id,
			email: self.email.clone(),
			email_verified: true,
			preferred_name: format!("Dev sign-in ({})", self.email), // the sidebar says that this is dev sign-in
			permissions: self.permissions.clone(),
		}
	}

	/// The user a token of [`Self::tokens`] was issued to.
	fn of_token(&self, token: &str) -> Option<Self> {
		let (user_id, email) = token.split_once(':')?.1.split_once(':')?;
		Some(Self {
			user_id: Uuid::parse_str(user_id).ok()?,
			email: email.to_owned(),
			permissions: self.permissions.clone(),
		})
	}

	/// A pair as concierge would issue one; the access token outlives a working day, so a dev
	/// session rarely rotates (when it does, it rotates through [`Refresher`] as usual). Each
	/// names its user: they are sealed in the session row, which is all a dev session has to say
	/// whose it is, across restarts and rotations.
	fn tokens(&self) -> Result<Tokens, ConciergeError> {
		let now = Timestamp::now();
		let token = || {
			random_token()
				.map(|r| Zeroizing::new(format!("{r}:{}:{}", self.user_id, self.email)))
				.map_err(|e| ConciergeError::Failed(format!("{e:#}")))
		};
		Ok(Tokens {
			access: token()?,
			access_expires_at: now + SignedDuration::from_hours(12),
			refresh: token()?,
			refresh_expires_at: now + SignedDuration::from_hours(24 * 30),
		})
	}
}

/// Follows the scope's streams into the panel until `stop`, [`catch_up`] every `FOLLOW_EVERY`.
/// Nothing under dev sign-in, which has no concierge.
pub async fn follow(panel: Panel, concierge: Concierge, stop: tokio::sync::watch::Receiver<bool>) {
	if let Backend::Dev(_) = concierge.backend {
		return;
	}
	crate::every(FOLLOW_EVERY, stop, "following concierge's scope streams", || catch_up(&panel, &concierge)).await;
}

/// Applies the scope's streams up to their end: each page with its cursor, asked again at once
/// while pages come full. Nothing under dev sign-in.
pub async fn catch_up(panel: &Panel, concierge: &Concierge) -> eyre::Result<()> {
	let Backend::Grpc(g) = &concierge.backend else { return Ok(()) };
	//LOOP: until a page comes short
	loop {
		let (told, next) = g.scope_page(panel.concierge_cursor(Stream::ScopeEvents).await?).await.map_err(|e| eyre::eyre!(e))?;
		let full = told.len() >= PAGE as usize;
		panel.apply_scope(&told, next).await?;
		if !full {
			break;
		}
	}
	//LOOP: until a page comes short
	loop {
		let (events, next) = g.lifecycle_page(panel.concierge_cursor(Stream::UserLifecycle).await?).await.map_err(|e| eyre::eyre!(e))?;
		let full = events.len() >= PAGE as usize;
		panel.apply_lifecycle(&events, next).await?;
		if !full {
			break;
		}
	}
	Ok(())
}

#[derive(Clone)]
enum Backend {
	Grpc(Arc<Grpc>),
	Dev(Arc<DevIdentity>),
}

struct Grpc {
	auth: AuthServiceClient<Channel>,
	directory: UserDirectoryClient<Channel>,
	scope: ScopeEventsClient<Channel>,
	lifecycle: UserEventsClient<Channel>,
	catalogs: ScopeCatalogServiceClient<Channel>,
	switches: ScopeChannelServiceClient<Channel>,
	secret: Zeroizing<String>,
	channels: channels::Channels,
}

impl Grpc {
	/// `req` carrying the client credential (concierge's "Service callers").
	fn credentialed<T>(&self, message: T) -> Result<Request<T>, ConciergeError> {
		let mut req = Request::new(message);
		let bearer: MetadataValue<_> = format!("Bearer {}", *self.secret)
			.parse()
			.map_err(|_| ConciergeError::Failed("a client secret that is not a header value".into()))?;
		req.metadata_mut().insert("authorization", bearer);
		req.metadata_mut().insert("x-ev-client-id", MetadataValue::from_static(CLIENT_ID));
		Ok(req)
	}

	async fn scope_page(&self, after: i64) -> Result<(Vec<Told>, i64), ConciergeError> {
		let page = self
			.scope
			.clone()
			.pull_scope_events(self.credentialed(PullScopeEventsRequest { after_position: after, limit: PAGE })?)
			.await?
			.into_inner();
		let mut told = Vec::new();
		for e in page.events {
			// an event from before concierge carried it says none
			if !e.auth_subject.is_empty() {
				told.push(Told::Subject {
					user_id: user_id(&e.user_id)?,
					auth_subject: e.auth_subject.clone(),
				});
			}
			match e.kind() {
				scope_event::Kind::GrantsChanged => told.push(Told::Grants {
					user_id: user_id(&e.user_id)?,
					sequence: sequence(e.sequence)?,
					permissions: e.grants.ok_or_else(|| ConciergeError::Failed("GRANTS_CHANGED without its grants".into()))?.permissions,
				}),
				scope_event::Kind::MemberJoined => {
					let m = e.member.ok_or_else(|| ConciergeError::Failed("MEMBER_JOINED without its member".into()))?;
					told.push(Told::Joined {
						user_id: user_id(&e.user_id)?,
						lifecycle_sequence: sequence(m.lifecycle_sequence)?,
						active: match m.status.as_str() {
							"active" => true,
							"disabled" => false,
							other => return Err(ConciergeError::Failed(format!("a member's status {other:?}"))),
						},
						email_verified: m.email_verified,
					});
				}
				scope_event::Kind::ScopeChanged => {}
				scope_event::Kind::Unspecified => return Err(ConciergeError::Failed("a scope event of no kind".into())),
			}
		}
		Ok((told, page.next_position))
	}

	async fn lifecycle_page(&self, after: i64) -> Result<(Vec<Lifecycle>, i64), ConciergeError> {
		let page = self
			.lifecycle
			.clone()
			.pull_user_lifecycle(self.credentialed(PullUserLifecycleRequest { after_position: after, limit: PAGE })?)
			.await?
			.into_inner();
		let events = page
			.events
			.into_iter()
			.map(|e| {
				use user_lifecycle_event::Kind;
				Ok(Lifecycle {
					user_id: user_id(&e.user_id)?,
					sequence: sequence(e.sequence)?,
					occurred_at: Timestamp::from_second(e.occurred_at).map_err(|_| ConciergeError::Failed("occurred_at out of range".into()))?,
					change: match e.kind() {
						Kind::Suspended => Change::Suspended,
						Kind::Reinstated => Change::Reinstated,
						Kind::SessionsRevoked => Change::SessionsRevoked,
						Kind::Created | Kind::KycChanged | Kind::RoleChanged | Kind::PermissionsChanged => Change::Other,
						Kind::Unspecified => return Err(ConciergeError::Failed("a lifecycle event of no kind".into())),
					},
				})
			})
			.collect::<Result<_, ConciergeError>>()?;
		Ok((events, page.next_position))
	}
}

fn user_id(id: &str) -> Result<Uuid, ConciergeError> {
	Uuid::parse_str(id).map_err(|_| ConciergeError::Failed(format!("a user id {id:?} that is not a UUID")))
}

fn sequence(s: u64) -> Result<i64, ConciergeError> {
	i64::try_from(s).map_err(|_| ConciergeError::Failed(format!("a sequence {s} past SQLite's integers")))
}

impl std::fmt::Debug for Concierge {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match &self.backend {
			Backend::Grpc(_) => f.debug_struct("Concierge").finish_non_exhaustive(),
			Backend::Dev(who) => f.debug_tuple("Concierge::Dev").field(who).finish(),
		}
	}
}

impl Refresher for Concierge {
	async fn refresh(&self, refresh_token: &str) -> Result<Tokens, RefreshError> {
		let (auth, secret) = match &self.backend {
			Backend::Grpc(g) => (&g.auth, &g.secret),
			Backend::Dev(who) =>
				return who
					.of_token(refresh_token)
					.ok_or(RefreshError::Rejected)?
					.tokens()
					.map_err(|e| RefreshError::Failed(eyre::eyre!(e))),
		};
		let answer = auth
			.clone()
			.refresh_client_token(RefreshClientTokenRequest {
				client_id: CLIENT_ID.to_owned(),
				client_secret: secret.to_string(),
				refresh_token: refresh_token.to_owned(),
			})
			.await
			.map_err(ConciergeError::from)
			.and_then(|r| issued(r.into_inner()));
		match answer {
			Ok(issued) => Ok(issued.tokens),
			Err(ConciergeError::Refused(_)) => Err(RefreshError::Rejected),
			Err(ConciergeError::Unavailable(why)) => Err(RefreshError::Unavailable(why)),
			Err(e @ ConciergeError::Failed(_)) => Err(RefreshError::Failed(eyre::eyre!(e))),
		}
	}
}

fn issued(r: ClientTokenResponse) -> Result<Issued, ConciergeError> {
	let at = |secs: i64, what: &str| Timestamp::from_second(secs).map_err(|_| ConciergeError::Failed(format!("{what} out of range")));
	Ok(Issued {
		user_id: Uuid::parse_str(&r.user_id).map_err(|_| ConciergeError::Failed("a token pair for a user id that is not a UUID".into()))?,
		tokens: Tokens {
			access_expires_at: at(r.access_expires_at, "access_expires_at")?,
			refresh_expires_at: at(r.refresh_expires_at, "refresh_expires_at")?,
			access: Zeroizing::new(r.access_token),
			refresh: Zeroizing::new(r.refresh_token),
		},
	})
}
