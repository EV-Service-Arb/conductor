//! Signing in and the conductor's own API end to end: the real router and a real SQLite file, with a
//! fake concierge speaking the vendored gRPC contract on a local port.

use std::{
	collections::{BTreeSet, HashMap},
	sync::{Arc, Mutex},
};

use axum::{
	Router,
	body::{Body, to_bytes},
	http::{HeaderMap, Method, Request, StatusCode, header},
};
use jiff::{SignedDuration, Timestamp};
use sa_alerts::Locale;
use sa_auth::{PermissionSet, SA_ADMIN, SA_OPERATOR};
use sa_contracts::concierge::v1::{
	self as pb,
	auth_service_server::{AuthService, AuthServiceServer},
	scope_catalog_service_server::{ScopeCatalogService, ScopeCatalogServiceServer},
	scope_channel_service_server::{ScopeChannelService, ScopeChannelServiceServer},
	scope_events_server::{ScopeEvents, ScopeEventsServer},
	user_directory_server::{UserDirectory, UserDirectoryServer},
	user_events_server::{UserEvents, UserEventsServer},
};
use sa_panel::{
	alerts::{Directory, Hub, Switches},
	session::pkce_challenge,
	testing::{TestDb, admin, operator, panel, settled, told, topics},
};
use sa_server::{
	alerts::Alerting,
	concierge::{CLIENT_ID, Concierge, channels::offer},
	http,
	outlets::Networks,
	signin::{SignIn, SignInConfig},
	telegram::BotName,
};
use serde_json::{Value, json};
use tonic::{Code, Request as GrpcRequest, Response as GrpcResponse, Status, transport::server::TcpIncoming};
use tower::ServiceExt;

const SECRET: &str = "the-panel-client-secret";
const PANEL: &str = "http://panel.test";
const CODE: &str = "code-1";

// ── the fake concierge ───────────────────────────────────────────────────────────────────

const OPERATOR: &str = "0190a7c4-0000-7000-8000-000000000001";

const OUTSIDER: &str = "0190a7c4-0000-7000-8000-000000000002";
const ADMIN: &str = "0190a7c4-0000-7000-8000-000000000003";
#[derive(Default)]
struct Fake {
	/// The challenge the browser was sent to concierge with, as the test read it off the
	/// redirect: what concierge would have stored with the code.
	challenge: Option<String>,
	/// Who the next code is issued to, and how long its access token lives.
	next_user: Option<(String, SignedDuration)>,
	exchanges: u32,
	refreshes: u32,
	/// access token → the profile `GetMe` answers, or the refusal.
	profiles: HashMap<String, Result<pb::UserProfile, Code>>,
	/// refresh token → user id.
	refresh_tokens: HashMap<String, String>,
	/// How long `ExchangeCode` and `GetMe` take to answer.
	exchange_delay: std::time::Duration,
	me_delay: std::time::Duration,
	me_calls: u32,
	/// The next `GetMe` fails with this, once.
	me_fails_once: Option<Code>,
	/// Every catalog published, and whether the next is refused.
	published: Vec<pb::PublishCatalogRequest>,
	refuse_catalog: bool,
	/// The scope's stream and the lifecycle's, their positions their index + 1.
	scope_events: Vec<pb::ScopeEvent>,
	lifecycle: Vec<pb::UserLifecycleEvent>,
	/// Whether it keeps channel switches; one from before them does not.
	keeps_channels: bool,
	/// The `sa` scope catalog in force.
	scope_catalog: Option<pb::ScopeCatalog>,
	/// `(user id, channel)` switched off, for `sa` and for the whole account.
	off: BTreeSet<(String, String)>,
	account_off: BTreeSet<(String, String)>,
	channels_down: bool,
	channel_reads: u32,
}
impl Fake {
	fn channels(&self, user: &str) -> pb::ScopeChannels {
		if user != OPERATOR {
			return pb::ScopeChannels::default();
		}
		let declared = self.scope_catalog.iter().flat_map(|c| &c.notification_channels).map(|c| c.channel.as_str());
		let channels = ["in_app", "email"].into_iter().chain(declared).map(|channel| {
			let key = (user.to_owned(), channel.to_owned());
			pb::ProductChannel {
				channel: channel.to_owned(),
				enabled: !self.off.contains(&key),
				account_enabled: !self.account_off.contains(&key),
				..Default::default()
			}
		});
		pb::ScopeChannels { channels: channels.collect() }
	}
}

#[derive(Clone, Default)]
struct FakeConcierge(Arc<Mutex<Fake>>);

impl FakeConcierge {
	fn with<R>(&self, f: impl FnOnce(&mut Fake) -> R) -> R {
		f(&mut self.0.lock().unwrap())
	}
}

fn tokens(fake: &mut Fake, user_id: &str, access_ttl: SignedDuration) -> pb::ClientTokenResponse {
	let now = Timestamp::now();
	let n = fake.exchanges + fake.refreshes;
	let access = format!("access-{user_id}-{n}");
	let refresh = format!("refresh-{user_id}-{n}");
	let profile = fake.profiles.values().find_map(|p| p.as_ref().ok().filter(|p| p.user_id == user_id).cloned());
	if let Some(profile) = profile {
		fake.profiles.insert(access.clone(), Ok(profile));
	}
	fake.refresh_tokens.insert(refresh.clone(), user_id.to_owned());
	pb::ClientTokenResponse {
		access_token: access,
		access_expires_at: (now + access_ttl).as_second(),
		refresh_token: refresh,
		refresh_expires_at: (now + SignedDuration::from_hours(24 * 30)).as_second(),
		user_id: user_id.to_owned(),
	}
}

// The panel calls only the RPCs implemented here; the rest exist because the trait does.
#[tonic::async_trait]
impl AuthService for FakeConcierge {
	async fn exchange_code(&self, req: GrpcRequest<pb::ExchangeCodeRequest>) -> Result<GrpcResponse<pb::ClientTokenResponse>, Status> {
		let r = req.into_inner();
		tokio::time::sleep(self.with(|f| f.exchange_delay)).await;
		self.with(|f| {
			f.exchanges += 1;
			if r.client_id != CLIENT_ID || r.client_secret != SECRET {
				return Err(Status::unauthenticated("client"));
			}
			let pkce_ok = f.challenge.as_deref() == Some(pkce_challenge(&r.code_verifier).as_str());
			if r.code != CODE || r.redirect_uri != format!("{PANEL}/auth/callback") || !pkce_ok {
				return Err(Status::unauthenticated("code"));
			}
			let (user, ttl) = f.next_user.clone().ok_or_else(|| Status::permission_denied("policy"))?;
			Ok(GrpcResponse::new(tokens(f, &user, ttl)))
		})
	}

	async fn refresh_client_token(&self, req: GrpcRequest<pb::RefreshClientTokenRequest>) -> Result<GrpcResponse<pb::ClientTokenResponse>, Status> {
		let r = req.into_inner();
		self.with(|f| {
			f.refreshes += 1;
			if r.client_secret != SECRET {
				return Err(Status::unauthenticated("client"));
			}
			let user = f.refresh_tokens.remove(&r.refresh_token).ok_or_else(|| Status::unauthenticated("refresh"))?;
			Ok(GrpcResponse::new(tokens(f, &user, SignedDuration::from_mins(15))))
		})
	}

	async fn publish_catalog(&self, req: GrpcRequest<pb::PublishCatalogRequest>) -> Result<GrpcResponse<pb::PublishCatalogResponse>, Status> {
		let r = req.into_inner();
		self.with(|f| {
			if r.client_id != CLIENT_ID || r.client_secret != SECRET {
				return Err(Status::unauthenticated("client"));
			}
			if f.refuse_catalog {
				return Err(Status::failed_precondition("older than the stored catalog"));
			}
			f.published.push(r);
			Ok(GrpcResponse::new(pb::PublishCatalogResponse {}))
		})
	}

	async fn refresh(&self, _: GrpcRequest<pb::RefreshRequest>) -> Result<GrpcResponse<pb::TokenResponse>, Status> {
		Err(Status::unimplemented("refresh"))
	}

	async fn logout(&self, _: GrpcRequest<pb::LogoutRequest>) -> Result<GrpcResponse<pb::LogoutResponse>, Status> {
		Err(Status::unimplemented("logout"))
	}

	async fn list_sessions(&self, _: GrpcRequest<pb::ListSessionsRequest>) -> Result<GrpcResponse<pb::ListSessionsResponse>, Status> {
		Err(Status::unimplemented("list_sessions"))
	}

	async fn revoke_session(&self, _: GrpcRequest<pb::RevokeSessionRequest>) -> Result<GrpcResponse<pb::RevokeSessionResponse>, Status> {
		Err(Status::unimplemented("revoke_session"))
	}

	async fn jwks(&self, _: GrpcRequest<pb::JwksRequest>) -> Result<GrpcResponse<pb::JwksResponse>, Status> {
		Err(Status::unimplemented("jwks"))
	}
}

#[tonic::async_trait]
impl UserDirectory for FakeConcierge {
	async fn get_me(&self, req: GrpcRequest<pb::GetMeRequest>) -> Result<GrpcResponse<pb::UserProfile>, Status> {
		let bearer = req
			.metadata()
			.get("authorization")
			.and_then(|v| v.to_str().ok())
			.and_then(|v| v.strip_prefix("Bearer "))
			.map(str::to_owned);
		tokio::time::sleep(self.with(|f| f.me_delay)).await;
		if let Some(code) = self.with(|f| {
			f.me_calls += 1;
			f.me_fails_once.take()
		}) {
			return Err(Status::new(code, "once"));
		}
		let answer = self.with(|f| bearer.and_then(|b| f.profiles.get(&b).cloned()));
		match answer {
			Some(Ok(p)) => Ok(GrpcResponse::new(p)),
			Some(Err(code)) => Err(Status::new(code, "refused")),
			None => Err(Status::unauthenticated("token")),
		}
	}

	async fn update_profile(&self, _: GrpcRequest<pb::UpdateProfileRequest>) -> Result<GrpcResponse<pb::UserProfile>, Status> {
		Err(Status::unimplemented("update_profile"))
	}

	async fn revoke_tokens(&self, _: GrpcRequest<pb::RevokeTokensRequest>) -> Result<GrpcResponse<pb::RevokeTokensResponse>, Status> {
		Err(Status::unimplemented("revoke_tokens"))
	}

	async fn disable_user(&self, _: GrpcRequest<pb::DisableUserRequest>) -> Result<GrpcResponse<pb::DisableUserResponse>, Status> {
		Err(Status::unimplemented("disable_user"))
	}

	async fn hold_user(&self, _: GrpcRequest<pb::HoldUserRequest>) -> Result<GrpcResponse<pb::HoldUserResponse>, Status> {
		Err(Status::unimplemented("hold_user"))
	}

	async fn reinstate_user(&self, _: GrpcRequest<pb::ReinstateUserRequest>) -> Result<GrpcResponse<pb::ReinstateUserResponse>, Status> {
		Err(Status::unimplemented("reinstate_user"))
	}

	async fn set_kyc_level(&self, _: GrpcRequest<pb::SetKycLevelRequest>) -> Result<GrpcResponse<pb::SetKycLevelResponse>, Status> {
		Err(Status::unimplemented("set_kyc_level"))
	}

	async fn list_users(&self, _: GrpcRequest<pb::ListUsersRequest>) -> Result<GrpcResponse<pb::ListUsersResponse>, Status> {
		Err(Status::unimplemented("list_users"))
	}

	async fn get_user(&self, _: GrpcRequest<pb::GetUserRequest>) -> Result<GrpcResponse<pb::UserProfile>, Status> {
		Err(Status::unimplemented("get_user"))
	}

	async fn set_role(&self, _: GrpcRequest<pb::SetRoleRequest>) -> Result<GrpcResponse<pb::SetRoleResponse>, Status> {
		Err(Status::unimplemented("set_role"))
	}

	async fn grant_permission(&self, _: GrpcRequest<pb::GrantPermissionRequest>) -> Result<GrpcResponse<pb::GrantPermissionResponse>, Status> {
		Err(Status::unimplemented("grant_permission"))
	}

	async fn revoke_permission(&self, _: GrpcRequest<pb::RevokePermissionRequest>) -> Result<GrpcResponse<pb::RevokePermissionResponse>, Status> {
		Err(Status::unimplemented("revoke_permission"))
	}

	async fn list_grants(&self, _: GrpcRequest<pb::ListGrantsRequest>) -> Result<GrpcResponse<pb::ListGrantsResponse>, Status> {
		Err(Status::unimplemented("list_grants"))
	}
}

/// The client credential, as concierge's service callers present it.
fn credentialed<T>(req: &GrpcRequest<T>) -> Result<(), Status> {
	let m = req.metadata();
	let ok = m.get("x-ev-client-id").is_some_and(|v| v == CLIENT_ID) && m.get("authorization").is_some_and(|v| v.to_str().is_ok_and(|v| v == format!("Bearer {SECRET}")));
	ok.then_some(()).ok_or_else(|| Status::unauthenticated("client credential"))
}

/// The page of `events` past `after`, its positions their index + 1.
fn page<T: Clone>(events: &[T], after: i64, limit: u32) -> (Vec<T>, i64) {
	let from = usize::try_from(after).unwrap();
	let page: Vec<T> = events.iter().skip(from).take(limit as usize).cloned().collect();
	let next = after + i64::try_from(page.len()).unwrap();
	(page, next)
}

#[tonic::async_trait]
impl ScopeEvents for FakeConcierge {
	async fn pull_scope_events(&self, req: GrpcRequest<pb::PullScopeEventsRequest>) -> Result<GrpcResponse<pb::PullScopeEventsResponse>, Status> {
		credentialed(&req)?;
		let r = req.into_inner();
		let (events, next_position) = self.with(|f| page(&f.scope_events, r.after_position, r.limit));
		Ok(GrpcResponse::new(pb::PullScopeEventsResponse { events, next_position }))
	}
}

#[tonic::async_trait]
impl UserEvents for FakeConcierge {
	async fn pull_user_lifecycle(&self, req: GrpcRequest<pb::PullUserLifecycleRequest>) -> Result<GrpcResponse<pb::PullUserLifecycleResponse>, Status> {
		credentialed(&req)?;
		let r = req.into_inner();
		let (events, next_position) = self.with(|f| page(&f.lifecycle, r.after_position, r.limit));
		Ok(GrpcResponse::new(pb::PullUserLifecycleResponse { events, next_position }))
	}
}

#[tonic::async_trait]
impl ScopeCatalogService for FakeConcierge {
	async fn publish_scope_catalog(&self, req: GrpcRequest<pb::PublishScopeCatalogRequest>) -> Result<GrpcResponse<pb::PublishScopeCatalogResponse>, Status> {
		credentialed(&req)?;
		let r = req.into_inner();
		self.with(|f| {
			if f.scope_catalog.as_ref().is_some_and(|c| c.version >= r.version) {
				return Err(Status::failed_precondition("not newer than the stored catalog"));
			}
			f.scope_catalog = Some(pb::ScopeCatalog {
				namespace: "sa".into(),
				version: r.version,
				approval_kinds: r.approval_kinds,
				notification_topics: r.notification_topics,
				notification_channels: r.notification_channels,
				notification_settings_path: r.notification_settings_path,
			});
			Ok(GrpcResponse::new(pb::PublishScopeCatalogResponse {}))
		})
	}

	async fn get_scope_catalog(&self, req: GrpcRequest<pb::GetScopeCatalogRequest>) -> Result<GrpcResponse<pb::ScopeCatalog>, Status> {
		credentialed(&req)?;
		self.with(|f| f.scope_catalog.clone())
			.map(GrpcResponse::new)
			.ok_or_else(|| Status::not_found("nothing published yet"))
	}
}

#[tonic::async_trait]
impl ScopeChannelService for FakeConcierge {
	async fn get_scope_channels(&self, req: GrpcRequest<pb::GetScopeChannelsRequest>) -> Result<GrpcResponse<pb::ScopeChannels>, Status> {
		credentialed(&req)?;
		self.with(|f| {
			f.channel_reads += 1;
			match (f.keeps_channels, f.channels_down) {
				(false, _) => Err(Status::unimplemented("unknown service")),
				(true, true) => Err(Status::unavailable("down")),
				(true, false) => Ok(GrpcResponse::new(f.channels(&req.get_ref().user_id))),
			}
		})
	}

	async fn set_scope_channel(&self, req: GrpcRequest<pb::SetScopeChannelRequest>) -> Result<GrpcResponse<pb::ScopeChannels>, Status> {
		credentialed(&req)?;
		let token = req.metadata().get("x-ev-user-token").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
		let r = req.into_inner();
		self.with(|f| {
			let holder = f.profiles.get(&token).and_then(|p| p.as_ref().ok()).map(|p| p.user_id.clone());
			let user = holder.ok_or_else(|| Status::unauthenticated("user token"))?;
			if user != r.user_id {
				return Err(Status::permission_denied("another user's token"));
			}
			if !f.channels(&user).channels.iter().any(|c| c.channel == r.channel) {
				return Err(Status::invalid_argument("unknown_channel: not declared"));
			}
			let key = (user.clone(), r.channel);
			if r.enabled {
				f.off.remove(&key);
			} else {
				f.off.insert(key);
			}
			Ok(GrpcResponse::new(f.channels(&user)))
		})
	}
}

/// Serves the fake on a free port for the life of the test; its address.
async fn serve_fake(fake: FakeConcierge) -> String {
	let incoming = TcpIncoming::bind("127.0.0.1:0".parse().unwrap()).unwrap();
	let addr = incoming.local_addr().unwrap();
	let server = tonic::transport::Server::builder()
		.add_service(AuthServiceServer::new(fake.clone()))
		.add_service(UserDirectoryServer::new(fake.clone()))
		.add_service(ScopeEventsServer::new(fake.clone()))
		.add_service(UserEventsServer::new(fake.clone()))
		.add_service(ScopeCatalogServiceServer::new(fake.clone()))
		.add_service(ScopeChannelServiceServer::new(fake))
		.serve_with_incoming(incoming);
	// Dropped with the test's runtime; a failure shows up as UNAVAILABLE in the assertions.
	let _server = tokio::spawn(server);
	format!("http://{addr}")
}

/// `who@example.com`, holding `permissions` in `sa`.
fn profile(user_id: &str, who: &str, permissions: &[&str]) -> pb::UserProfile {
	pb::UserProfile {
		user_id: user_id.to_owned(),
		email: format!("{who}@example.com"),
		email_verified: true,
		preferred_name: "Ann".to_owned(),
		permissions: permissions.iter().chain(sa_auth::SA_EVERYONE.members).map(|p| (*p).to_owned()).collect(),
		..Default::default()
	}
}

// ── a browser ────────────────────────────────────────────────────────────────────────────

#[derive(Default)]
struct Browser {
	jar: HashMap<String, String>,
}
impl Browser {
	async fn send(&mut self, app: &Router, method: Method, uri: &str, body: Option<Value>, csrf: bool) -> Answer {
		let mut req = Request::builder().method(method).uri(uri);
		let cookie: Vec<String> = self.jar.iter().map(|(k, v)| format!("{k}={v}")).collect();
		if !cookie.is_empty() {
			req = req.header(header::COOKIE, cookie.join("; "));
		}
		if csrf && let Some(t) = self.jar.get("sa_csrf") {
			req = req.header("x-sa-csrf", t);
		}
		let req = match body {
			Some(b) => req.header(header::CONTENT_TYPE, "application/json").body(Body::from(b.to_string())),
			None => req.body(Body::empty()),
		};
		let res = app.clone().oneshot(req.unwrap()).await.unwrap();
		for c in res.headers().get_all(header::SET_COOKIE) {
			let c = c.to_str().unwrap();
			let (pair, attrs) = c.split_once(';').unwrap_or((c, ""));
			let (k, v) = pair.split_once('=').unwrap();
			if attrs.contains("Max-Age=0") {
				self.jar.remove(k);
			} else {
				self.jar.insert(k.to_owned(), v.to_owned());
			}
		}
		let status = res.status();
		let headers = res.headers().clone();
		let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
		Answer {
			status,
			headers,
			body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
		}
	}

	async fn get(&mut self, app: &Router, uri: &str) -> Answer {
		self.send(app, Method::GET, uri, None, false).await
	}

	async fn post(&mut self, app: &Router, uri: &str, body: Value) -> Answer {
		self.send(app, Method::POST, uri, Some(body), true).await
	}

	/// `/auth/login` → (concierge) → `/auth/callback`; the callback's answer.
	async fn sign_in(&mut self, app: &Router, fake: &FakeConcierge, state_override: Option<&str>) -> Answer {
		self.sign_in_from(app, fake, "/auth/login", state_override).await
	}

	/// [`Self::sign_in`], starting at `login` (`/auth/login?…`).
	async fn sign_in_from(&mut self, app: &Router, fake: &FakeConcierge, login: &str, state_override: Option<&str>) -> Answer {
		let login = self.get(app, login).await;
		assert_eq!(login.status, StatusCode::FOUND);
		let location = login.headers[header::LOCATION].to_str().unwrap().to_owned();
		assert!(location.starts_with("http://concierge.test/api/auth/authorize?client_id=sa&"), "{location}");
		assert!(location.contains("redirect_uri=http%3A%2F%2Fpanel.test%2Fauth%2Fcallback"), "{location}");
		let param = |name: &str| location.split(['?', '&']).find_map(|p| p.strip_prefix(&format!("{name}="))).unwrap().to_owned();
		fake.with(|f| f.challenge = Some(param("code_challenge")));
		let state = state_override.map_or_else(|| param("state"), str::to_owned);
		self.get(app, &format!("/auth/callback?code={CODE}&state={state}")).await
	}
}

struct Answer {
	status: StatusCode,
	headers: HeaderMap,
	body: Value,
}

async fn setup(db: &TestDb) -> (Router, FakeConcierge, sa_panel::Panel) {
	setup_with(db, http::Limits::default()).await
}

async fn setup_with(db: &TestDb, limits: http::Limits) -> (Router, FakeConcierge, sa_panel::Panel) {
	let fake = FakeConcierge::default();
	let addr = serve_fake(fake.clone()).await;
	let panel = panel(db).await;
	let concierge = Concierge::try_new(&addr, SECRET.to_owned().into()).unwrap();
	let app = http::app(
		SignIn::new(
			panel.clone(),
			concierge,
			SignInConfig {
				panel_origin: format!("{PANEL}/"),
				concierge_origin: "http://concierge.test".to_owned(),
			},
		),
		None,
		None,
		limits,
		None,
		None,
		None,
		sa_server::testing::sandbox(),
		None,
	);
	(app, fake, panel)
}

// ── the tests ────────────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn an_operator_signs_in_and_signs_out() {
	let db = TestDb::create().await;
	let (app, fake, _) = setup(&db).await;
	fake.with(|f| {
		f.profiles.insert("seed-operator".into(), Ok(profile(OPERATOR, "investor", SA_OPERATOR.members)));
		f.next_user = Some((OPERATOR.into(), SignedDuration::from_mins(15)));
	});
	let mut b = Browser::default();

	let code = |a: Answer| (a.status, a.body["code"].clone());
	assert_eq!(code(b.get(&app, "/api/v1/me").await), (StatusCode::UNAUTHORIZED, json!("unauthenticated")), "no session yet");
	let cb = b.sign_in(&app, &fake, None).await;
	assert_eq!(cb.status, StatusCode::SEE_OTHER);
	assert_eq!(cb.headers[header::LOCATION], "/");
	assert_eq!(cb.headers[header::CACHE_CONTROL], "no-store");
	assert!(b.jar.contains_key("sa_session"));
	assert!(b.jar.contains_key("sa_csrf"));
	assert!(!b.jar.contains_key("sa_prelogin"), "the pre-login is single-use");

	let me = b.get(&app, "/api/v1/me").await;
	assert_eq!(me.status, StatusCode::OK, "{}", me.body);
	assert_eq!(
		me.body,
		json!({"user_id": OPERATOR, "email": "investor@example.com", "preferred_name": "Ann", "permissions": operator(), "dev_sign_in": false, "acting": null})
	);
	assert_eq!(me.headers[header::CACHE_CONTROL], "no-store");

	let no_csrf = b.send(&app, Method::POST, "/api/v1/access/requests", Some(json!({"need": "sa:admin"})), false).await;
	assert_eq!(code(no_csrf), (StatusCode::FORBIDDEN, json!("csrf")), "a write without the CSRF header");
	let asked = b.post(&app, "/api/v1/access/requests", json!({"need": "sa:admin"})).await;
	assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.body);
	assert_eq!(code(b.get(&app, "/api/v1/sources").await), (StatusCode::FORBIDDEN, json!("forbidden")), "sources are an admin's");

	let no_csrf = b.send(&app, Method::POST, "/auth/logout", None, false).await;
	assert_eq!(code(no_csrf), (StatusCode::FORBIDDEN, json!("csrf")));
	let session = b.jar["sa_session"].clone();
	assert_eq!(b.send(&app, Method::POST, "/auth/logout", None, true).await.status, StatusCode::NO_CONTENT);
	assert!(b.jar.is_empty(), "{:?}", b.jar);
	b.jar.insert("sa_session".into(), session);
	assert_eq!(b.get(&app, "/api/v1/me").await.status, StatusCode::UNAUTHORIZED, "the session is gone server-side");
	assert_eq!(fake.with(|f| f.exchanges), 1);
}

#[tokio::test]
async fn a_forged_callback_never_presents_the_code() {
	let db = TestDb::create().await;
	let (app, fake, _) = setup(&db).await;
	fake.with(|f| f.next_user = Some((OPERATOR.into(), SignedDuration::from_mins(15))));

	let mut b = Browser::default();
	let cb = b.sign_in(&app, &fake, Some("0000")).await;
	assert_eq!(cb.status, StatusCode::BAD_REQUEST);
	assert!(!b.jar.contains_key("sa_session"));

	let mut stranger = Browser::default();
	let cb = stranger.get(&app, &format!("/auth/callback?code={CODE}&state=abc")).await;
	assert_eq!(cb.status, StatusCode::BAD_REQUEST, "no pre-login cookie at all");
	assert_eq!(fake.with(|f| f.exchanges), 0);

	let cb = stranger.get(&app, "/auth/callback?error=access_denied").await;
	assert_eq!(cb.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn every_account_signs_in_and_its_permissions_open_the_sections() {
	let db = TestDb::create().await;
	let (app, fake, _) = setup(&db).await;

	// An account holding nothing here signs in, and is shown nothing.
	fake.with(|f| {
		f.profiles.insert(
			"seed-outsider".into(),
			Ok(pb::UserProfile {
				permissions: vec![], // no member of the scope: not even sa:everyone
				..profile(OUTSIDER, "investor", &[])
			}),
		);
		f.next_user = Some((OUTSIDER.into(), SignedDuration::from_mins(15)));
	});
	let mut outsider = Browser::default();
	assert_eq!(outsider.sign_in(&app, &fake, None).await.status, StatusCode::SEE_OTHER);
	let me = outsider.get(&app, "/api/v1/me").await;
	assert_eq!((me.status, &me.body["permissions"]), (StatusCode::OK, &json!([])), "{}", me.body);
	assert_eq!(outsider.get(&app, "/api/v1/sources").await.status, StatusCode::FORBIDDEN);

	fake.with(|f| {
		f.profiles.insert("seed-admin".into(), Ok(profile(ADMIN, "admin", SA_ADMIN.members)));
		f.next_user = Some((ADMIN.into(), SignedDuration::from_mins(15)));
	});
	let mut admin = Browser::default();
	admin.sign_in(&app, &fake, None).await;
	assert_eq!(admin.get(&app, "/api/v1/me").await.body["permissions"], json!(sa_panel::testing::admin()));
	let added = admin
		.post(
			&app,
			"/api/v1/sources",
			json!({"key_id": "vifnet-site", "kind": "site", "brands": ["vifnet"], "origin": "https://vifnet.site"}),
		)
		.await;
	assert_eq!(added.status, StatusCode::CREATED, "{}", added.body);
	assert_eq!(added.body["secret"].as_str().unwrap().len(), 64);
	let listed = admin.get(&app, "/api/v1/sources").await;
	assert_eq!(listed.body["sources"][0]["key_id"], "vifnet-site");
	assert!(listed.body["sources"][0].get("secret").is_none(), "a secret is shown once");
	let again = admin
		.post(
			&app,
			"/api/v1/sources",
			json!({"key_id": "vifnet-site", "kind": "site", "brands": ["vifnet"], "origin": "https://vifnet.site"}),
		)
		.await;
	assert_eq!(again.status, StatusCode::CONFLICT);
	assert_eq!(admin.send(&app, Method::DELETE, "/api/v1/sources/vifnet-site", None, true).await.status, StatusCode::NO_CONTENT);

	// concierge revokes the operator (signed out of evinvest.ltd): GetMe refuses, and the
	// session is closed here too.
	fake.with(|f| {
		f.profiles.insert("seed-operator".into(), Ok(profile(OPERATOR, "investor", SA_OPERATOR.members)));
		f.next_user = Some((OPERATOR.into(), SignedDuration::from_mins(15)));
	});
	let mut op = Browser::default();
	op.sign_in(&app, &fake, None).await;
	fake.with(|f| {
		for p in f.profiles.values_mut() {
			if p.as_ref().is_ok_and(|p| p.user_id == OPERATOR) {
				*p = Err(Code::Unauthenticated);
			}
		}
	});
	let me = op.get(&app, "/api/v1/me").await;
	assert_eq!(me.status, StatusCode::UNAUTHORIZED, "{}", me.body);
	assert!(!op.jar.contains_key("sa_session"), "the cookie is cleared");
}

#[tokio::test]
async fn a_stale_access_token_is_rotated_once() {
	let db = TestDb::create().await;
	let (app, fake, _) = setup(&db).await;
	fake.with(|f| {
		f.profiles.insert("seed-operator".into(), Ok(profile(OPERATOR, "investor", SA_OPERATOR.members)));
		// Inside the refresh margin from the start.
		f.next_user = Some((OPERATOR.into(), SignedDuration::from_secs(5)));
	});
	let mut b = Browser::default();
	b.sign_in(&app, &fake, None).await;
	let me = b.get(&app, "/api/v1/me").await;
	assert_eq!(me.status, StatusCode::OK, "{}", me.body);
	assert_eq!(fake.with(|f| f.refreshes), 1);
	assert_eq!(b.get(&app, "/api/v1/me").await.status, StatusCode::OK);
	assert_eq!(fake.with(|f| f.refreshes), 1, "the rotated token is fresh: no second refresh");
}

#[tokio::test]
async fn concierge_down_is_a_503_not_a_sign_out() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	// Nothing listens there.
	let concierge = Concierge::try_new("http://127.0.0.1:9", SECRET.to_owned().into()).unwrap();
	let app = http::app(
		SignIn::new(
			panel.clone(),
			concierge,
			SignInConfig {
				panel_origin: PANEL.to_owned(),
				concierge_origin: "http://concierge.test".to_owned(),
			},
		),
		None,
		None,
		http::Limits::default(),
		None,
		None,
		None,
		sa_server::testing::sandbox(),
		None,
	);
	let now = Timestamp::now();
	let tokens = sa_panel::session::Tokens {
		access: "a".to_owned().into(),
		refresh: "r".to_owned().into(),
		access_expires_at: now + SignedDuration::from_mins(15),
		refresh_expires_at: now + SignedDuration::from_hours(24),
	};
	let opened = panel.open_session(OPERATOR.parse().unwrap(), &tokens, now).await.unwrap();
	let mut b = Browser::default();
	b.jar.insert("sa_session".into(), opened.cookie.to_string());
	let me = b.get(&app, "/api/v1/me").await;
	assert_eq!(me.status, StatusCode::SERVICE_UNAVAILABLE, "{}", me.body);
	assert!(b.jar.contains_key("sa_session"), "the session survives concierge being down");
}

/// Seeds the fake with a user and makes the next code theirs.
fn user(fake: &FakeConcierge, id: &str, who: &str, permissions: &[&str]) {
	fake.with(|f| {
		f.profiles.insert(format!("seed-{id}"), Ok(profile(id, who, permissions)));
		f.next_user = Some((id.into(), SignedDuration::from_mins(15)));
	});
}

// ── security review of #2 ────────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_callback_is_redeemed_once() {
	let db = TestDb::create().await;
	let (app, fake, _) = setup(&db).await;
	user(&fake, OPERATOR, "investor", SA_OPERATOR.members);
	let mut b = Browser::default();
	let login = b.get(&app, "/auth/login").await;
	let location = login.headers[header::LOCATION].to_str().unwrap().to_owned();
	let param = |name: &str| location.split(['?', '&']).find_map(|p| p.strip_prefix(&format!("{name}="))).unwrap().to_owned();
	fake.with(|f| f.challenge = Some(param("code_challenge")));
	let prelogin = b.jar["sa_prelogin"].clone();
	let callback = format!("/auth/callback?code={CODE}&state={}", param("state"));
	assert_eq!(b.get(&app, &callback).await.status, StatusCode::SEE_OTHER);

	// The same URL and the same pre-login cookie again, as a replay would have them.
	let mut replay = Browser::default();
	replay.jar.insert("sa_prelogin".into(), prelogin);
	let again = replay.get(&app, &callback).await;
	assert_eq!(again.status, StatusCode::BAD_REQUEST);
	assert!(!replay.jar.contains_key("sa_session"));
	assert_eq!(fake.with(|f| f.exchanges), 1, "the code is presented once");
	let csp = again.headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
	assert_eq!(csp, "default-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'");
	assert_eq!(again.headers["x-content-type-options"], "nosniff");
}

#[tokio::test]
async fn a_pages_policy_reports_come_back_without_a_session() {
	let db = TestDb::create().await;
	let (app, _, _) = setup(&db).await;
	let report = |body: &'static str| {
		let req = axum::http::Request::post("/api/csp")
			.header(header::CONTENT_TYPE, "application/csp-report")
			.body(axum::body::Body::from(body))
			.unwrap();
		app.clone().oneshot(req)
	};
	let seen = r#"{"csp-report":{"document-uri":"https://sa.test/?gmb=3","effective-directive":"script-src-elem","blocked-uri":"https://evil.test/x.js","disposition":"enforce"}}"#;
	assert_eq!(report(seen).await.unwrap().status(), StatusCode::NO_CONTENT);
	for bad in ["{}", "nope"] {
		assert_eq!(report(bad).await.unwrap().status(), StatusCode::BAD_REQUEST, "{bad}");
	}
}

#[tokio::test]
async fn auth_and_api_shed_and_time_out() {
	let db = TestDb::create().await;
	let limits = http::Limits {
		auth_concurrent: 1,
		api_timeout: std::time::Duration::from_millis(300),
		..Default::default()
	};
	let (app, fake, _) = setup_with(&db, limits).await;
	user(&fake, OPERATOR, "investor", SA_OPERATOR.members);
	fake.with(|f| f.exchange_delay = std::time::Duration::from_millis(500));

	// One slow callback holds /auth's only slot: the next /auth request is shed, not queued.
	let mut slow = Browser::default();
	let mut other = Browser::default();
	let (signed_in, shed) = tokio::join!(slow.sign_in(&app, &fake, None), async {
		tokio::time::sleep(std::time::Duration::from_millis(150)).await;
		other.get(&app, "/auth/login").await
	});
	assert_eq!(signed_in.status, StatusCode::SEE_OTHER);
	assert_eq!(shed.status, StatusCode::SERVICE_UNAVAILABLE);
	assert_eq!(shed.headers["x-content-type-options"], "nosniff");

	// GetMe slower than /api/v1's budget: 503, and the session stays.
	fake.with(|f| f.me_delay = std::time::Duration::from_millis(400));
	let me = slow.get(&app, "/api/v1/me").await;
	assert_eq!(me.status, StatusCode::SERVICE_UNAVAILABLE, "{}", me.body);
	fake.with(|f| f.me_delay = std::time::Duration::ZERO);
	assert_eq!(slow.get(&app, "/api/v1/me").await.status, StatusCode::OK);
}

#[tokio::test]
async fn key_changes_ask_concierge_afresh() {
	let db = TestDb::create().await;
	let (app, fake, _) = setup(&db).await;
	user(&fake, ADMIN, "investor", SA_ADMIN.members);
	let mut b = Browser::default();
	b.sign_in(&app, &fake, None).await;
	assert_eq!(b.get(&app, "/api/v1/me").await.body["permissions"], json!(admin()));

	let panel_key = b.post(&app, "/api/v1/sources", json!({"key_id": "hand", "kind": "panel", "brands": ["aquafix"]})).await;
	assert_eq!(panel_key.status, StatusCode::BAD_REQUEST, "{}", panel_key.body);
	for (body, why) in [
		(json!({"key_id": "aquafix-site", "kind": "site", "brands": ["aquafix"]}), "a site key without its origin"),
		(
			json!({"key_id": "aquafix-site", "kind": "site", "brands": ["aquafix"], "origin": "https://aquafix.top/"}),
			"an origin has no path",
		),
		(
			json!({"key_id": "aquafix-bot", "kind": "bot", "brands": ["aquafix"], "origin": "https://aquafix.top"}),
			"only a site has an origin",
		),
	] {
		let refused = b.post(&app, "/api/v1/sources", body).await;
		assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{why}: {}", refused.body);
	}
	let site = b
		.post(
			&app,
			"/api/v1/sources",
			json!({"key_id": "aquafix-site", "kind": "site", "brands": ["aquafix"], "origin": "https://aquafix.top"}),
		)
		.await;
	assert_eq!(site.status, StatusCode::CREATED, "{}", site.body);

	// The permission is taken away at concierge. Reads ride the cache for up to a minute; minting
	// and revoking keys do not.
	fake.with(|f| {
		for p in f.profiles.values_mut().flatten() {
			if p.user_id == ADMIN {
				*p = profile(ADMIN, "investor", &[]);
			}
		}
	});
	assert_eq!(b.get(&app, "/api/v1/sources").await.status, StatusCode::OK, "cached");
	let minted = b
		.post(
			&app,
			"/api/v1/sources",
			json!({"key_id": "vifnet-site", "kind": "site", "brands": ["vifnet"], "origin": "https://vifnet.site"}),
		)
		.await;
	assert_eq!(minted.status, StatusCode::FORBIDDEN, "{}", minted.body);
	let revoked = b.send(&app, Method::DELETE, "/api/v1/sources/aquafix-site", None, true).await;
	assert_eq!(revoked.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn revoking_act_as_ends_acting_by_the_next_getme() {
	let db = TestDb::create().await;
	let (app, fake, _) = setup(&db).await;
	user(&fake, OPERATOR, "derek", SA_OPERATOR.members);
	let mut derek = Browser::default();
	derek.sign_in(&app, &fake, None).await;
	derek.get(&app, "/api/v1/me").await;
	user(&fake, ADMIN, "investor", SA_ADMIN.members);
	let mut b = Browser::default();
	b.sign_in(&app, &fake, None).await;
	let started = b.send(&app, Method::PUT, "/api/v1/me/acting", Some(json!({"user_id": OPERATOR})), true).await;
	assert_eq!(started.status, StatusCode::NO_CONTENT, "{}", started.body);
	assert_eq!(b.get(&app, "/api/v1/me").await.body["user_id"], OPERATOR);

	fake.with(|f| {
		for p in f.profiles.values_mut().flatten() {
			if p.user_id == ADMIN {
				*p = profile(ADMIN, "investor", SA_OPERATOR.members);
			}
		}
	});
	let write = b.post(&app, "/api/v1/sources", json!({"key_id": "hand", "kind": "site", "brands": ["aquafix"]})).await;
	assert_eq!(write.status, StatusCode::FORBIDDEN, "a write asks concierge afresh, and is the actor's own again: {}", write.body);
	let me = b.get(&app, "/api/v1/me").await.body;
	assert_eq!((&me["user_id"], &me["acting"]), (&json!(ADMIN), &json!(null)));
}

#[tokio::test]
async fn signing_in_again_and_out_closes_the_old_sessions() {
	let db = TestDb::create().await;
	let (app, fake, _) = setup(&db).await;
	user(&fake, OPERATOR, "investor", SA_OPERATOR.members);

	let mut laptop = Browser::default();
	laptop.sign_in(&app, &fake, None).await;
	let first = laptop.jar["sa_session"].clone();
	fake.with(|f| f.next_user = Some((OPERATOR.into(), SignedDuration::from_mins(15))));
	laptop.sign_in(&app, &fake, None).await;
	assert_ne!(laptop.jar["sa_session"], first);
	let mut stale = Browser::default();
	stale.jar.insert("sa_session".into(), first);
	assert_eq!(stale.get(&app, "/api/v1/me").await.status, StatusCode::UNAUTHORIZED, "the replaced session is closed");

	let mut phone = Browser::default();
	fake.with(|f| f.next_user = Some((OPERATOR.into(), SignedDuration::from_mins(15))));
	phone.sign_in(&app, &fake, None).await;
	assert_eq!(phone.get(&app, "/api/v1/me").await.status, StatusCode::OK, "cached now");
	assert_eq!(laptop.send(&app, Method::POST, "/auth/logout", None, true).await.status, StatusCode::NO_CONTENT);
	assert_eq!(phone.get(&app, "/api/v1/me").await.status, StatusCode::UNAUTHORIZED, "signed out everywhere");
}

#[tokio::test]
async fn a_getme_timeout_is_asked_once_more() {
	let db = TestDb::create().await;
	let (app, fake, _) = setup(&db).await;
	user(&fake, OPERATOR, "investor", SA_OPERATOR.members);
	fake.with(|f| f.me_fails_once = Some(Code::DeadlineExceeded));
	let mut b = Browser::default();
	b.sign_in(&app, &fake, None).await;
	let me = b.get(&app, "/api/v1/me").await;
	assert_eq!(me.status, StatusCode::OK, "a GetMe timeout is asked once more");
	assert_eq!(fake.with(|f| f.me_calls), 2);
	assert_eq!(me.headers["x-content-type-options"], "nosniff");
}

// ── the Alerts page ──────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn the_alerts_page_links_telegram_and_sets_what_is_told() {
	let db = TestDb::create().await;
	let fake = FakeConcierge::default();
	let addr = serve_fake(fake.clone()).await;
	let panel = panel(&db).await;
	let concierge = Concierge::try_new(&addr, SECRET.to_owned().into()).unwrap();
	let sign_in = SignIn::new(
		panel.clone(),
		concierge.clone(),
		SignInConfig {
			panel_origin: PANEL.to_owned(),
			concierge_origin: "http://concierge.test".to_owned(),
		},
	);
	let alerting = Alerting {
		hub: Hub {
			panel: panel.clone(),
			outlets: Networks {
				telegram: Some(social_networks_adapters::notify::telegram::Bot::try_new("http://127.0.0.1:9", "1:unused".to_owned().into()).unwrap()),
				..Networks::default()
			},
			concierge,
			feeds: sa_server::forward::Forward::new(sign_in.clone(), sa_server::testing::services(&"http://127.0.0.1:9".parse().unwrap())),
			locale: Locale::Ru,
			cabinet: "http://concierge.test".parse().unwrap(),
			origin: PANEL.parse().unwrap(),
		},
		bot: BotName::new(Some("@evinvest_sa_bot".into())),
	};
	let app = http::app(
		sign_in.clone(),
		None,
		None,
		http::Limits::default(),
		Some(alerting),
		None,
		None,
		sa_server::testing::sandbox(),
		None,
	);
	let off = http::app(sign_in, None, None, http::Limits::default(), None, None, None, sa_server::testing::sandbox(), None);
	user(&fake, OPERATOR, "investor", SA_OPERATOR.members);
	// A private chat whose user's access was last confirmed long ago, and denied: the gate's GetMe
	// renews it.
	let pool = db.pool().await;
	let operator_id = uuid::Uuid::parse_str(OPERATOR).unwrap();
	sqlx::query("INSERT INTO alert_access (user_id, permissions, confirmed_at, display_name) VALUES ($1, NULL, $2, 'x')")
		.bind(operator_id)
		.bind("2026-01-01T00:00:00Z".parse::<jiff::Timestamp>().unwrap().as_microsecond())
		.execute(&pool)
		.await
		.unwrap();
	let destination: i64 = sqlx::query_scalar(
		"INSERT INTO alert_destinations (user_id, method, private, urgent, important, info, filter, created_at) \
		 VALUES ($1, 'telegram', 1, 'now', 'now', 'off', '{\"gmails\":[],\"trades\":[],\"brands\":[],\"gmbs\":[]}', 0) RETURNING id",
	)
	.bind(operator_id)
	.fetch_one(&pool)
	.await
	.unwrap();
	sqlx::query("INSERT INTO telegram_destinations (destination_id, kind, chat_id) VALUES ($1, 'private', 7)")
		.bind(destination)
		.execute(&pool)
		.await
		.unwrap();
	let mut b = Browser::default();
	assert_eq!(b.get(&app, "/api/v1/alerts").await.status, StatusCode::UNAUTHORIZED);
	b.sign_in(&app, &fake, None).await;

	let got = b.get(&app, "/api/v1/alerts").await;
	assert_eq!(got.status, StatusCode::OK, "{}", got.body);
	let rules: Vec<&str> = got.body["rules"].as_array().unwrap().iter().map(|r| r["rule"].as_str().unwrap()).collect();
	assert!(rules.contains(&"new_lead"), "an operator's: {rules:?}");
	assert!(!rules.contains(&"payment_received"), "payments are the admins': {rules:?}");
	assert!(!rules.contains(&"review_gone"), "no GMB, no review rules: {rules:?}");
	assert_eq!(got.body["rules"][0], json!({"rule": "new_lead", "family": "leads", "default": "urgent", "tier": null}));
	let cadences = json!({"urgent": "now", "important": "now", "info": "off"});
	let any = json!({"gmails": [], "trades": [], "brands": [], "gmbs": []});
	assert_eq!(
		(&got.body["methods"], &got.body["bot"], &got.body["hours"], &got.body["destinations"]),
		(
			&json!(["telegram"]),
			&json!("@evinvest_sa_bot"),
			&json!(null),
			&json!([{"id": destination, "method": "telegram", "private": true, "kind": "private", "topic_id": null, "title": null, "cadences": cadences,
				"rules": {}, "filter": any, "dead": null}]),
		)
	);
	let (permissions, name): (Option<String>, String) = sqlx::query_as("SELECT permissions, display_name FROM alert_access").fetch_one(&pool).await.unwrap();
	let permissions: PermissionSet = serde_json::from_str(&permissions.unwrap()).unwrap();
	assert_eq!((permissions, name.as_str()), (operator(), "Ann"), "the gate's GetMe confirmed the access");

	assert_eq!(
		b.send(&app, Method::POST, "/api/v1/alerts/telegram/link", None, false).await.status,
		StatusCode::FORBIDDEN,
		"CSRF"
	);
	let seen: Option<i64> = sqlx::query_scalar("SELECT last_seen_at FROM sessions").fetch_one(&pool).await.unwrap();
	assert!(seen.is_some(), "the gate marks the session used");
	let asked = fake.with(|f| f.me_calls);
	let link = b.send(&app, Method::POST, "/api/v1/alerts/telegram/link", None, true).await;
	assert_eq!(fake.with(|f| f.me_calls), asked + 1, "a link token asks concierge afresh");
	assert_eq!(link.status, StatusCode::CREATED, "{}", link.body);
	let url = link.body["url"].as_str().unwrap();
	let token = url.strip_prefix("https://t.me/evinvest_sa_bot?start=").unwrap();
	assert!(token.len() == 43, "{url}");
	assert!(token.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'), "{url}");

	let one = format!("/api/v1/alerts/destinations/{destination}");
	let set = |rules: serde_json::Value| json!({"title": null, "cadences": {"urgent": "unread", "important": "hourly", "info": "daily"}, "rules": rules, "filter": any});
	let muted = b.send(&app, Method::PUT, &one, Some(set(json!({"new_lead": "off"}))), true).await;
	assert_eq!(muted.status, StatusCode::OK, "{}", muted.body);
	assert_eq!(
		(&muted.body["destinations"][0]["rules"], &muted.body["destinations"][0]["cadences"]["urgent"]),
		(&json!({"new_lead": "off"}), &json!("unread"))
	);
	let admins = b.send(&app, Method::PUT, &one, Some(set(json!({"payment_received": "now"}))), true).await;
	assert_eq!(admins.status, StatusCode::BAD_REQUEST, "payments are the admins'");
	let unknown = b.send(&app, Method::PUT, &one, Some(set(json!({"review_low": "now"}))), true).await;
	assert_eq!(unknown.status, StatusCode::BAD_REQUEST, "not a rule");

	let tier = b.send(&app, Method::PUT, "/api/v1/alerts/rules/new_lead", Some(json!({"tier": "info"})), true).await;
	assert_eq!((tier.status, &tier.body["rules"][0]["tier"]), (StatusCode::OK, &json!("info")));
	let closed = b.send(&app, Method::PUT, "/api/v1/alerts/rules/meter_held", Some(json!({"tier": "info"})), true).await;
	assert_eq!(closed.status, StatusCode::BAD_REQUEST, "not open to them");
	let hours = |tz: &str, quiet: serde_json::Value| json!({"tz": tz, "daily": 480, "quiet": quiet, "snoozed_until": null});
	let set_hours = b.send(&app, Method::PUT, "/api/v1/alerts/hours", Some(hours("Europe/Paris", json!([1320, 420]))), true).await;
	assert_eq!((set_hours.status, &set_hours.body["hours"]["quiet"]), (StatusCode::OK, &json!([1320, 420])));
	for wrong in [hours("Mars/Olympus", json!(null)), hours("UTC", json!([60, 60])), hours("UTC", json!([0, 1440]))] {
		assert_eq!(
			b.send(&app, Method::PUT, "/api/v1/alerts/hours", Some(wrong.clone()), true).await.status,
			StatusCode::BAD_REQUEST,
			"{wrong}"
		);
	}

	let inbox = b.get(&app, "/api/v1/alerts/inbox?tier=urgent&unread=true&locale=en").await;
	assert_eq!(
		(inbox.status, &inbox.body),
		(StatusCode::OK, &json!({"alerts": [], "unread": {"urgent": 0, "important": 0, "info": 0}}))
	);
	assert_eq!(b.get(&app, "/api/v1/alerts/inbox/1?locale=en").await.status, StatusCode::NOT_FOUND);
	let read = b.send(&app, Method::POST, "/api/v1/alerts/inbox/read", Some(json!({"ids": null, "up_to": 1})), true).await;
	assert_eq!(read.status, StatusCode::NO_CONTENT);
	let pressed = b.send(&app, Method::POST, "/api/v1/alerts/inbox/1/press?locale=en", Some(json!({"button": "take"})), true).await;
	assert_eq!(pressed.status, StatusCode::NOT_FOUND);
	// Mail's way out is open: its token is its only say.
	assert_eq!(b.send(&app, Method::POST, "/api/alerts/unsubscribe?token=x", None, false).await.status, StatusCode::BAD_REQUEST);

	assert_eq!(b.send(&app, Method::DELETE, &one, None, true).await.status, StatusCode::NO_CONTENT);
	assert_eq!(b.send(&app, Method::DELETE, &one, None, true).await.status, StatusCode::NOT_FOUND);
	assert_eq!(b.get(&app, "/api/v1/alerts").await.body["destinations"], json!([]));

	// Without a hub nothing can be added, and there is nothing to link.
	assert_eq!(b.get(&off, "/api/v1/alerts").await.body["methods"], json!([]));
	assert_eq!(
		b.send(&off, Method::POST, "/api/v1/alerts/telegram/link", None, true).await.status,
		StatusCode::SERVICE_UNAVAILABLE
	);
}

/// The channels' switches are concierge's: declared once it can keep them, read and set through the
/// conductor with the person's own token, and standing while concierge is down.
#[tokio::test]
async fn a_channel_is_switched_at_concierge() {
	let db = TestDb::create().await;
	let fake = FakeConcierge::default();
	let addr = serve_fake(fake.clone()).await;
	let concierge = Concierge::try_new(&addr, SECRET.to_owned().into()).unwrap();
	let sign_in = SignIn::new(
		panel(&db).await,
		concierge.clone(),
		SignInConfig {
			panel_origin: PANEL.to_owned(),
			concierge_origin: "http://concierge.test".to_owned(),
		},
	);
	let app = http::app(sign_in, None, None, http::Limits::default(), None, None, None, sa_server::testing::sandbox(), None);
	user(&fake, OPERATOR, "investor", SA_OPERATOR.members);
	let mut b = Browser::default();
	b.sign_in(&app, &fake, None).await;
	let operator: uuid::Uuid = OPERATOR.parse().unwrap();
	let telegram = "/api/v1/alerts/channels/telegram";
	let (_stop, stopped) = tokio::sync::watch::channel(false);
	let offer = |version| tokio::time::timeout(std::time::Duration::from_secs(1), offer(concierge.clone(), version, stopped.clone()));

	assert!(offer(7).await.is_err(), "a concierge from before the switches is asked again");
	assert!(
		fake.with(|f| f.scope_catalog.is_none()),
		"and is published nothing: it would drop the channels, the version spent"
	);
	let none = b.get(&app, "/api/v1/alerts/channels").await;
	assert_eq!((none.status, none.body), (StatusCode::OK, json!({"offered": false, "channels": []})));
	let early = b.send(&app, Method::PUT, telegram, Some(json!({"enabled": false})), true).await;
	assert_eq!((early.status, &early.body["code"]), (StatusCode::SERVICE_UNAVAILABLE, &json!("unavailable")));
	assert_eq!(Directory::switches(&concierge, operator).await.unwrap(), Switches::Unkept);

	let topic = pb::NotificationTopicSpec {
		topic: "sa:news".into(),
		..Default::default()
	};
	fake.with(|f| {
		f.keeps_channels = true;
		f.scope_catalog = Some(pb::ScopeCatalog {
			namespace: "sa".into(),
			version: 6,
			notification_topics: vec![topic.clone()],
			..Default::default()
		});
	});
	offer(7).await.expect("in force at once");
	let held = fake.with(|f| f.scope_catalog.clone()).unwrap();
	assert_eq!((held.version, held.notification_topics.as_slice()), (7, &[topic][..]), "what was published there stays");
	assert_eq!(held.notification_channels.iter().map(|c| c.channel.as_str()).collect::<Vec<_>>(), ["telegram", "push"]);
	assert_eq!(held.notification_settings_path, "/user/alerts/settings");
	offer(7).await.expect("a restart finds them in force");

	fake.with(|f| f.account_off.insert((OPERATOR.into(), "email".into())));
	let off = b.send(&app, Method::PUT, telegram, Some(json!({"enabled": false})), true).await;
	let channels = json!({"offered": true, "channels": [
		{"method": "email", "enabled": true, "account_enabled": false},
		{"method": "telegram", "enabled": false, "account_enabled": true},
		{"method": "push", "enabled": true, "account_enabled": true},
	]});
	assert_eq!((off.status, &off.body), (StatusCode::OK, &channels), "with the person's own token");
	assert_eq!(b.get(&app, "/api/v1/alerts/channels").await.body, channels);
	let slack = b.send(&app, Method::PUT, "/api/v1/alerts/channels/slack", Some(json!({"enabled": false})), true).await;
	assert_eq!(slack.status, StatusCode::BAD_REQUEST, "no switch");
	assert_eq!(
		b.send(&app, Method::PUT, telegram, Some(json!({"enabled": true})), false).await.status,
		StatusCode::FORBIDDEN,
		"CSRF"
	);

	let push = Switches::On([sa_core::alerts::Method::Push].into());
	let reads = fake.with(|f| f.channel_reads);
	assert_eq!(Directory::switches(&concierge, operator).await.unwrap(), push, "both switches on");
	assert_eq!(fake.with(|f| f.channel_reads), reads, "the last answer stands for a while");
	fake.with(|f| f.channels_down = true);
	assert_eq!(b.get(&app, "/api/v1/alerts/channels").await.status, StatusCode::SERVICE_UNAVAILABLE);
	assert_eq!(Directory::switches(&concierge, operator).await.unwrap(), push, "as last known");
	let stranger: uuid::Uuid = OUTSIDER.parse().unwrap();
	assert!(Directory::switches(&concierge, stranger).await.is_err(), "nothing known of them");
	fake.with(|f| f.channels_down = false);
	let asked = fake.with(|f| f.channel_reads);
	assert!(Directory::switches(&concierge, stranger).await.is_err(), "nor asked again at once");
	assert_eq!(fake.with(|f| f.channel_reads), asked);
}

// ── permissions ──────────────────────────────────────────────────────────────────────────

/// A signed-in caller holding nothing in `sa` is shown nothing: every `/api/v1` route but `/me`,
/// the access requests and the alerts answers 403; with every permission, none
/// of them does. The live socket opens for both: what it tells, everyone is told.
#[tokio::test]
async fn no_permission_opens_no_section() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let app = |permissions: PermissionSet, email: &str| {
		let who = sa_server::concierge::DevIdentity {
			user_id: sa_server::concierge::DevIdentity::named(email),
			permissions,
			email: email.to_owned(),
		};
		let config = SignInConfig {
			panel_origin: PANEL.to_owned(),
			concierge_origin: PANEL.to_owned(),
		};
		http::app(
			SignIn::new(panel.clone(), Concierge::dev(who), config),
			None,
			None,
			http::Limits::default(),
			None,
			None,
			None,
			sa_server::testing::sandbox(),
			None,
		)
	};
	let document = http::document();
	// a socket's handshake is asked below
	let routes: Vec<(Method, &str, bool)> = document
		.operations()
		.filter(|(_, _, op)| !op.extensions.contains_key("x-socket"))
		.map(|(path, method, op)| (method.to_uppercase().parse().unwrap(), path, op.extensions.contains_key("x-permission")))
		.collect();
	let open: BTreeSet<&str> = routes.iter().filter(|r| !r.2).map(|r| r.1).collect();
	assert_eq!(
		open,
		std::collections::BTreeSet::from([
			"/me",
			"/me/acting",
			"/me/layouts/{dock}",
			"/me/layouts/{dock}/{band}",
			"/openapi.json",
			"/gmbs/{id}/mail",
			"/gmbs/{id}/watch",
			"/gmbs/{id}/scorecard",
			"/mail/auto",
			"/mail/cases",
			"/mail/cases/{id}",
			"/mail/cases/{id}/draft",
			"/mail/cases/{id}/given",
			"/mail/settings",
			"/mail/stats",
			"/gmbs/{id}/documents",
			"/gmbs/{id}/documents/{document}",
			"/gmbs/{id}/scans",
			"/gmbs/{id}/schedules",
			"/schedules/{id}/stop",
			"/scans",
			"/scans/drops",
			"/scans/batches",
			"/scans/batches/{id}",
			"/keywords/ideas",
			"/keywords/volumes",
			"/scans/quote",
			"/scans/sources",
			"/scans/{id}",
			"/scans/{id}/actions",
			"/scans/{id}/resume",
			"/scans/{id}/stop",
			"/mail/drafts/{id}",
			"/mail/drafts/{id}/restore",
			"/mail/drafts/{id}/send",
			"/mail/messages/{id}",
			"/access/requests",
			"/access/requests/mine",
			"/alerts",
			"/alerts/channels",
			"/alerts/inbox",
			"/alerts/inbox/read",
			"/alerts/inbox/{id}",
			"/alerts/inbox/{id}/photo",
			"/alerts/inbox/{id}/press",
			"/alerts/lead-step",
			"/alerts/rules/{rule}",
			"/alerts/hours",
			"/alerts/lead-step",
			"/alerts/destinations/{id}/left",
			"/alerts/destinations/{id}/test",
			"/alerts/destinations/{id}",
			"/gmails",
			"/gmails",
			"/gmails/{id}",
			"/gmails/{id}",
			"/gmbs/resolve",
			"/gmbs/suggest",
			"/gmbs",
			"/gmails/{id}/gmbs",
			"/gmbs/{id}",
			"/gmbs/{id}/state",
			"/gmbs/{id}",
			"/gmbs/enabled",
			"/gmbs/trade",
			"/gmbs/{id}/spots",
			"/gmbs/{id}/location",
			"/gmbs/{id}/location",
			"/gmbs/{id}/country",
			"/map",
			"/map/street_view",
			"/gmbs/{id}/spots",
			"/categories",
			"/categories/{trade}/{country}",
			"/categories/{trade}/{country}",
			"/categories/{trade}/{country}/head",
			"/categories/{trade}/{country}/history",
			"/category-versions/{id}",
			"/google-categories/{country}",
			"/library",
			"/library",
			"/library/{id}",
			"/library/{id}/versions",
			"/library/{id}/withdraw",
			"/library/studies",
			"/library/studies/{sha}/withdraw",
			"/brands",
			"/brands/{id}",
			"/premises",
			"/premises/{id}",
			"/replica",
			"/replica/accepted",
			"/replica/conflicts",
			"/replica/head",
			"/replica/prices",
			"/replica/push",
			"/replica/section",
			"/replica/spend",
			"/replica/state",
			"/brands/{id}/logo",
			"/brands/{id}/photos",
			"/brands/{id}/photos/{file}",
			"/gmbs/brand",
			"/gmbs/{id}/sync",
			"/gmbs/{id}/photos/{photo}",
			"/gmbs/{id}/review_replies",
			"/gmbs/{id}/review_replies/{review}",
			"/gmbs/{id}/log",
			"/gmbs/localfalcon",
			"/gmbs/localfalcon/read",
			"/gmbs/log",
			"/gmbs/{id}/mail",
			"/mail/cases",
			"/mail/cases/{id}",
			"/mail/cases/{id}/draft",
			"/mail/messages/{id}",
			"/mail/drafts/{id}",
			"/mail/drafts/{id}/restore",
			"/mail/drafts/{id}/send",
			"/mail/auto",
			"/gmbs/{id}/note",
			"/gmbs/{id}/note",
			"/gmails/{id}/connections",
			"/gmails/{id}/imap",
			"/gmails/{id}/maps_key",
			"/gmails/{id}/imap/test",
			"/gmails/{id}/maps_key/test",
			"/gmails/{id}/imap",
			"/gmails/{id}/maps_key",
			"/gmails/{id}/browser",
			"/gmails/{id}/browser/test",
			"/gmails/{id}/browser",
			"/gmails/{id}/browser/start",
			"/gmails/{id}/browser/stop",
			"/gmails/{id}/browser/pull",
			"/gmails/{id}/browser/thread",
			"/gmails/{id}/browser/film",
			"/gmails/{id}/business",
			"/gmails/{id}/business/consent",
			"/gmails/{id}/business/test",
			"/tokens",
			"/tokens/ledger",
			"/tokens/usage",
			"/trash",
			"/trash/gmails/{id}/restore",
			"/trash/gmbs/{id}/restore",
			"/trash/gmails/{id}",
			"/trash/gmbs/{id}",
			"/trash/settings",
			"/map/load",
			"/assistant/chats",
			"/assistant/chats",
			"/assistant/chats/{id}",
			"/assistant/chats/{id}/turns",
			"/assistant/chats/{id}/title",
			"/assistant/chats/{id}/pinned",
			"/assistant/chats/{id}/archived",
			"/assistant/chats/{id}",
			"/assistant/archived",
			"/assistant/chats/{id}/access",
			"/assistant/chats/{id}/members",
			"/assistant/chats/{id}/members/{user}",
			"/assistant/chats/{id}/general",
			"/assistant/people",
			"/categories/{trade}/{country}/kit",
			"/categories/{trade}/{country}/kit/drafts",
			"/categories/{trade}/{country}/kit/drafts/{draft}",
			"/categories/{trade}/{country}/kit/drafts/{draft}",
			"/gmbs/{id}/kit",
			"/gmbs/{id}/kit",
			"/gmbs/{id}/kit/shown",
			"/jobs/{brand}/{lead}/review",
			"/kits",
			"/kits/{slug}",
			"/kits/{slug}",
			"/kits/{slug}",
			"/areas",
			"/areas/{slug}",
			"/areas/{slug}",
			"/areas/{slug}/frame",
			"/kit/cities",
			"/kit/cities/{place_id}",
			"/kit/locality",
			"/assistant/chats/{id}/ask",
			"/assistant/chats/{id}/act"
		]),
		"every other route sits under a section"
	);
	for (permissions, email, holds) in [(PermissionSet::from_iter(Vec::<String>::new()), "nobody", false), (admin(), "admin", true)] {
		let app = app(permissions, &format!("{email}@localhost"));
		let mut b = Browser::default();
		let login = b.get(&app, "/auth/login").await;
		let callback = login.headers[header::LOCATION].to_str().unwrap().strip_prefix(PANEL).unwrap().to_owned();
		assert_eq!(b.get(&app, &callback).await.status, StatusCode::SEE_OTHER);
		for (method, path, gated) in &routes {
			let path: Vec<String> = path.split('/').map(|seg| if seg.starts_with('{') { "x".to_owned() } else { seg.to_owned() }).collect();
			let uri = format!("/api/v1{}", path.join("/"));
			let got = b.send(&app, method.clone(), &uri, Some(json!({})), true).await;
			let forbidden = got.status == StatusCode::FORBIDDEN;
			match (gated, holds) {
				(false, _) => assert!(!forbidden, "{method} {uri}: {}", got.body),
				(true, false) => assert!(forbidden, "{method} {uri}: {} {}", got.status, got.body),
				(true, true) => assert!(!forbidden, "{method} {uri}: {}", got.body),
			}
		}
		assert_eq!(b.get(&app, "/api/v1/alerts").await.status, StatusCode::OK, "alerts are everyone's");
		let cookie: Vec<String> = b.jar.iter().map(|(k, v)| format!("{k}={v}")).collect();
		let live = Request::get("/api/v1/live")
			.header(header::ORIGIN, PANEL)
			.header(header::COOKIE, cookie.join("; "))
			.body(Body::empty())
			.unwrap();
		let live = app.clone().oneshot(live).await.unwrap().status();
		assert_ne!(live, StatusCode::FORBIDDEN, "the live socket");
	}
}

/// Every write through `/api/v1` that commits is told on the bus by the tables whose rows it
/// changed; a refused write, or a read, by none. The first `GetMe` records the user.
#[tokio::test]
async fn every_committed_write_is_told_by_its_tables() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let who = sa_server::concierge::DevIdentity {
		user_id: sa_server::concierge::DevIdentity::named("admin@localhost"),
		permissions: admin(),
		email: "admin@localhost".to_owned(),
	};
	let config = SignInConfig {
		panel_origin: PANEL.to_owned(),
		concierge_origin: PANEL.to_owned(),
	};
	let app = http::app(
		SignIn::new(panel.clone(), Concierge::dev(who.clone()), config),
		None,
		None,
		http::Limits::default(),
		None,
		None,
		None,
		sa_server::testing::sandbox(),
		None,
	);
	let mut b = Browser::default();
	let login = b.get(&app, "/auth/login").await;
	let callback = login.headers[header::LOCATION].to_str().unwrap().strip_prefix(PANEL).unwrap().to_owned();
	assert_eq!(b.get(&app, &callback).await.status, StatusCode::SEE_OTHER);
	settled(&panel).await;
	let mut rx = panel.bus().subscribe();
	let chat = uuid::Uuid::now_v7();
	let made = b
		.send(&app, Method::POST, "/api/v1/assistant/chats", Some(json!({"id": chat, "title": null, "turns": []})), true)
		.await;
	assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
	assert_eq!(
		told(&panel, &mut rx).await,
		topics(&["alert_access", "assistant_chats", "users"]),
		"GetMe's first answer is recorded too"
	);
	let renamed = b
		.send(&app, Method::PUT, &format!("/api/v1/assistant/chats/{chat}/title"), Some(json!({"title": "x"})), true)
		.await;
	assert_eq!(renamed.status, StatusCode::OK, "{}", renamed.body);
	assert_eq!(told(&panel, &mut rx).await, topics(&["assistant_chats"]));
	let refused = b
		.send(&app, Method::POST, "/api/v1/assistant/chats", Some(json!({"id": chat, "title": null, "turns": []})), true)
		.await;
	assert_eq!(refused.status, StatusCode::CONFLICT);
	assert_eq!(told(&panel, &mut rx).await, topics(&[]), "a refused write");
	let key = b
		.send(&app, Method::POST, "/api/v1/sources", Some(json!({"key_id": "told", "kind": "sheet", "brands": ["fr"]})), true)
		.await;
	assert_eq!(key.status, StatusCode::CREATED, "{}", key.body);
	assert_eq!(told(&panel, &mut rx).await, topics(&["sources"]), "GetMe asked afresh, its answer unchanged, writes nothing");
	assert_eq!(b.get(&app, "/api/v1/sources").await.status, StatusCode::OK);
	assert_eq!(told(&panel, &mut rx).await, topics(&[]), "a read");
}

/// `/auth/login?return_to=` lands the browser back on a path of this origin, and refuses
/// anything a browser could read as another origin.
#[tokio::test]
async fn a_sign_in_returns_to_a_path_of_this_origin_only() {
	let db = TestDb::create().await;
	let (app, fake, _) = setup(&db).await;
	for evil in ["%2F%2Fevil.com", "https%3A%2F%2Fevil.com", "%2F%5Cevil.com", "evil.com", "%2Fa%0Ab", "%2Fa%20b"] {
		let got = Browser::default().get(&app, &format!("/auth/login?return_to={evil}")).await;
		assert_eq!(got.status, StatusCode::BAD_REQUEST, "{evil}");
		assert!(got.headers.get(header::LOCATION).is_none(), "{evil}");
	}
	user(&fake, OPERATOR, "investor", SA_OPERATOR.members);
	let cb = Browser::default()
		.sign_in_from(&app, &fake, "/auth/login?return_to=%2Freview_archive%3Ftab%3Dtargets", None)
		.await;
	assert_eq!(
		(cb.status, cb.headers[header::LOCATION].to_str().unwrap()),
		(StatusCode::SEE_OTHER, "/review_archive?tab=targets")
	);
	fake.with(|f| f.next_user = Some((OPERATOR.into(), SignedDuration::from_mins(15))));
	let cb = Browser::default().sign_in(&app, &fake, None).await;
	assert_eq!(cb.headers[header::LOCATION], "/", "none given");
}

/// `serve` publishes the `sa` catalog, versioned by PANEL_BUILD_EPOCH, before it serves; a
/// catalog concierge refuses fails the boot.
#[tokio::test]
async fn serve_publishes_the_catalog_first() {
	let db = TestDb::create().await;
	let fake = FakeConcierge::default();
	let addr = serve_fake(fake.clone()).await;
	let path = db.path().display().to_string();
	let history = db.history().display().to_string();
	let config = tempfile::NamedTempFile::with_suffix(".json").unwrap();
	std::fs::write(config.path(), r#"{ "google": [] }"#).unwrap();
	let config = config.path().display().to_string();
	let serve = || {
		tokio::process::Command::new(env!("CARGO_BIN_EXE_panel"))
			.args(["--config", config.as_str(), "serve", "--bind", "127.0.0.1:0"])
			.env_clear()
			.envs([
				("APP_ENV", "development"),
				("PANEL_DB_PATH", path.as_str()),
				("PANEL_HISTORY_DB_PATH", history.as_str()),
				("PANEL_DATA_KEY", &"0".repeat(64)),
				("PANEL_PUBLIC_ORIGIN", PANEL),
				("CONCIERGE_PUBLIC_ORIGIN", "http://concierge.test"),
				("CONCIERGE_GRPC_ADDR", addr.as_str()),
				("RP_CLIENT_SECRET_SA", SECRET),
				("PANEL_BUILD_EPOCH", "1791100000"),
				("CREDITS_START_CAP_MULTIPLE", "1"),
			])
			.stdout(std::process::Stdio::null())
			.stderr(std::process::Stdio::null())
			.kill_on_drop(true)
			.spawn()
			.unwrap()
	};
	let mut panel = serve();
	let published = tokio::time::timeout(std::time::Duration::from_secs(20), async {
		loop {
			if let Some(p) = fake.with(|f| f.published.first().cloned()) {
				return p;
			}
			tokio::time::sleep(std::time::Duration::from_millis(50)).await;
		}
	})
	.await
	.expect("serve publishes at boot");
	panel.kill().await.unwrap();
	let catalog = sa_auth::Catalog::collect("sa", 1_791_100_000);
	assert_eq!(published.version, catalog.version);
	assert_eq!(published.permissions, catalog.permissions.iter().cloned().collect::<Vec<_>>());
	let admin = published.aliases.iter().find(|a| a.name == "sa:admin").unwrap();
	assert_eq!(admin.delegates, ["sa:contractor", "sa:operator"], "an admin grants contractors and operators");

	fake.with(|f| f.refuse_catalog = true);
	let status = tokio::time::timeout(std::time::Duration::from_secs(20), serve().wait())
		.await
		.expect("a refused catalog ends the boot")
		.unwrap();
	assert!(!status.success(), "{status}");
}

#[tokio::test]
async fn switching_account_asks_concierge_for_the_chooser_and_leaves_the_browser_as_the_other() {
	let db = TestDb::create().await;
	let (app, fake, _) = setup(&db).await;
	user(&fake, OPERATOR, "investor", SA_OPERATOR.members);
	let mut b = Browser::default();
	b.sign_in(&app, &fake, None).await;
	let first_session = b.jar["sa_session"].clone();

	let login = b.get(&app, "/auth/login?prompt=select_account&return_to=%2Freview_archive").await;
	let location = login.headers[header::LOCATION].to_str().unwrap();
	assert!(location.ends_with("&prompt=select_account"), "{location}");

	user(&fake, ADMIN, "admin", SA_ADMIN.members);
	let cb = b.sign_in_from(&app, &fake, "/auth/login?prompt=select_account&return_to=%2Freview_archive", None).await;
	assert_eq!((cb.status, cb.headers[header::LOCATION].to_str().unwrap()), (StatusCode::SEE_OTHER, "/review_archive"));
	assert_eq!(b.get(&app, "/api/v1/me").await.body["user_id"], ADMIN);

	let mut stale = Browser::default();
	stale.jar.insert("sa_session".into(), first_session);
	assert_eq!(stale.get(&app, "/api/v1/me").await.status, StatusCode::UNAUTHORIZED, "the first account's session is closed");

	assert_eq!(b.get(&app, "/auth/login?prompt=login").await.status, StatusCode::BAD_REQUEST, "no other prompt is passed on");
}

/// concierge's account chip sends a browser holding several accounts here with the one to make
/// active; the hint goes on to concierge's authorize, and only a user id is one.
#[tokio::test]
async fn a_login_hint_is_passed_on_to_concierge() {
	let db = TestDb::create().await;
	let (app, _, _) = setup(&db).await;
	let mut b = Browser::default();
	let login = b.get(&app, &format!("/auth/login?login_hint={ADMIN}&return_to=%2Freview_archive")).await;
	assert_eq!(login.status, StatusCode::FOUND);
	let location = login.headers[header::LOCATION].to_str().unwrap();
	assert!(location.ends_with(&format!("&login_hint={ADMIN}")), "{location}");
	assert_eq!(b.get(&app, "/auth/login?login_hint=admin%40evinvest.ltd").await.status, StatusCode::BAD_REQUEST);
}

/// An MCP client's grant is no session: signing out of the panel leaves it be, and what its user may do
/// is what concierge's scope streams say, read with the conductor's client credential: a permission
/// withdrawn, a suspension and a reinstatement reach it, and concierge ending every session of the
/// user ends it.
#[tokio::test]
async fn a_grant_follows_concierge_not_a_session() {
	let db = TestDb::create().await;
	let fake = FakeConcierge::default();
	let addr = serve_fake(fake.clone()).await;
	let (app, _, panel) = {
		let panel = panel(&db).await;
		let concierge = Concierge::try_new(&addr, SECRET.to_owned().into()).unwrap();
		let sign_in = SignIn::new(
			panel.clone(),
			concierge,
			SignInConfig {
				panel_origin: format!("{PANEL}/"),
				concierge_origin: "http://concierge.test".to_owned(),
			},
		);
		let app = http::app(sign_in, None, None, http::Limits::default(), None, None, None, sa_server::testing::sandbox(), None);
		(app, (), panel)
	};
	fake.with(|f| {
		f.profiles.insert("seed-operator".into(), Ok(profile(OPERATOR, "investor", SA_OPERATOR.members)));
		f.next_user = Some((OPERATOR.into(), SignedDuration::from_mins(15)));
	});
	let mut b = Browser::default();
	assert_eq!(b.sign_in(&app, &fake, None).await.status, StatusCode::SEE_OTHER);
	assert_eq!(b.get(&app, "/api/v1/me").await.status, StatusCode::OK, "as the consent page's GetMe: the user is known");

	let now = Timestamp::now();
	let client = panel.register_client(&["http://127.0.0.1/callback".to_owned()], Some("Claude"), now).await.unwrap();
	let verifier = "a-verifier-of-forty-three-or-more-characters-0123456789";
	let grant = sa_panel::oauth::Grant {
		user_id: OPERATOR.parse().unwrap(),
		client_id: client.clone(),
		redirect_uri: "http://127.0.0.1/callback".to_owned(),
		challenge: pkce_challenge(verifier),
		approval: sa_wire::agent::Approval::Ask,
		permissions: operator(),
		email_verified: true,
		acting_as: None,
	};
	let code = panel.grant(&grant, now).await.unwrap();
	let request = sa_panel::oauth::TokenRequest {
		code: &code,
		client_id: &client,
		redirect_uri: "http://127.0.0.1/callback",
		verifier,
	};
	let pair = panel.redeem(request, now).await.unwrap().unwrap();
	let me = || {
		let (app, bearer) = (app.clone(), format!("Bearer {}", *pair.access));
		async move {
			let req = Request::get("/api/v1/me").header(header::AUTHORIZATION, bearer).body(Body::empty()).unwrap();
			let res = app.oneshot(req).await.unwrap();
			let status = res.status();
			let body = to_bytes(res.into_body(), 1 << 20).await.unwrap();
			(status, serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null))
		}
	};
	assert_eq!(me().await.1["permissions"], json!(operator()), "until concierge says otherwise, the consenting session's");
	assert_eq!(b.send(&app, Method::POST, "/auth/logout", None, true).await.status, StatusCode::NO_CONTENT);
	assert_eq!(me().await.0, StatusCode::OK, "signing out leaves the grant be");

	let follow = |until: (i64, i64)| {
		let (panel, concierge) = (panel.clone(), Concierge::try_new(&addr, SECRET.to_owned().into()).unwrap());
		async move {
			let (_stop, stopped) = tokio::sync::watch::channel(false);
			tokio::select! {
				() = sa_server::concierge::follow(panel.clone(), concierge, stopped) => unreachable!("follows until stopped"),
				() = async {
					while (panel.concierge_cursor(sa_panel::scope::Stream::ScopeEvents).await.unwrap(), panel.concierge_cursor(sa_panel::scope::Stream::UserLifecycle).await.unwrap()) != until {
						tokio::time::sleep(std::time::Duration::from_millis(20)).await;
					}
				} => {}
			}
		}
	};
	let grants = |sequence: u64, permissions: &[&str]| pb::ScopeEvent {
		event_id: format!("g{sequence}"),
		scope: "sa".into(),
		kind: pb::scope_event::Kind::GrantsChanged.into(),
		sequence,
		user_id: OPERATOR.into(),
		grants: Some(pb::ScopeGrants {
			permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
		}),
		..Default::default()
	};
	let lifecycle = |sequence: u64, kind: pb::user_lifecycle_event::Kind, at: Timestamp| pb::UserLifecycleEvent {
		user_id: OPERATOR.into(),
		kind: kind.into(),
		occurred_at: at.as_second(),
		event_id: format!("l{sequence}"),
		sequence,
		..Default::default()
	};
	fake.with(|f| {
		f.scope_events.push(grants(2, &["sa:sites:work:read"]));
		f.scope_events.push(grants(1, &[]));
		f.lifecycle.push(lifecycle(1, pb::user_lifecycle_event::Kind::Suspended, now));
	});
	follow((2, 1)).await;
	assert_eq!(me().await.0, StatusCode::FORBIDDEN, "suspended");
	fake.with(|f| f.lifecycle.push(lifecycle(2, pb::user_lifecycle_event::Kind::Reinstated, now)));
	follow((2, 2)).await;
	let (status, body) = me().await;
	assert_eq!(status, StatusCode::OK, "reinstated, nothing to reconnect: {body}");
	assert_eq!(body["permissions"], json!(["sa:sites:work:read"]), "the later sequence stands, whatever the order told");

	fake.with(|f| {
		f.lifecycle
			.push(lifecycle(3, pb::user_lifecycle_event::Kind::SessionsRevoked, Timestamp::now() + SignedDuration::from_secs(1)))
	});
	follow((2, 3)).await;
	assert_eq!(me().await.0, StatusCode::UNAUTHORIZED, "concierge ended every session: the grant with them");
	assert!(panel.refresh(&client, &pair.refresh, Timestamp::now()).await.unwrap().is_none());
}
