//! The authorization server MCP clients sign in through (OAuth 2.1: RFC 8414 and 9728 metadata,
//! RFC 7591 registration, the code with PKCE S256, rotated refresh tokens). A consent makes a
//! grant of the conductor's own ([`sa_panel::oauth`]): it outlives the browser's session and every
//! sign-in, until its user revokes it (`/me/connections`) or concierge withdraws it.
//!
//! ```text
//! GET  /mcp/authorize   client and redirect_uri registered, else 400 page (nothing redirected)
//!                       decision=deny → redirect_uri?error=access_denied
//!                       signed out → /auth/login?return_to=<this> → back
//!                       → the consent page: a form carrying the request and the CSRF token
//! POST /mcp/authorize   CSRF (the form's), the session's own user → the grant → redirect_uri?code&state
//!                       (the code: 60 s, once)
//!                       [acting=<email>: a replica grant, its tokens in that account: the caller's own, or
//!                        one they may act in (`sa:members:act_as`), lending their permissions]
//! POST /mcp/token       authorization_code: code + verifier + client_id + redirect_uri
//!                       refresh_token: refresh_token + client_id (rotated; presented again past
//!                       its grace, the grant is revoked)
//!                       → {access_token (1 h), refresh_token, expires_in}
//! ```

use axum::{
	Extension, Form, Json, Router,
	extract::{Query, State, rejection::QueryRejection},
	http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
	response::{Html, IntoResponse, NoContent, Redirect, Response},
	routing::{get, post},
};
use ev_lib::api::{Body, Ids, JsonSchema, Refusal};
use jiff::Timestamp;
use sa_auth::{Members, Own};
use sa_panel::{
	Panel,
	oauth::{Client, Connection, Grant, Pair, TokenRequest},
};
use sa_wire::agent::Approval;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
	api::{ApiResult, Code, Id},
	cookies::{self, CSRF_HEADER},
	http::{ApiRoute, FRESH, USER},
	signin::{self, Caller, Freshness, Page, SignIn, private},
};

/// Where the MCP endpoint is: the resource, and the issuer under it.
pub const PATH: &str = "/mcp";
const RESOURCE_METADATA: &str = "/.well-known/oauth-protected-resource/mcp";
const SERVER_METADATA: &str = "/.well-known/oauth-authorization-server/mcp";

/// A grant's level as its scope: `spend` lets the client spend without asking, `act` spend and
/// remove too; neither, it asks for both.
const SCOPES: [&str; 2] = ["spend", "act"];

const MAX_REDIRECT_URIS: usize = 8;
const MAX_URI: usize = 512;
const MAX_NAME: usize = 200;

/// What the consent page may load: nothing. Its form leaves for concierge and the client, so no
/// `form-action`.
const CONSENT_CSP: &str = "default-src 'self'; frame-ancestors 'none'; base-uri 'none'";

/// The longest name a key is given.
const MAX_KEY_NAME: usize = 100;

pub(crate) fn routes(sign_in: SignIn) -> Router {
	Router::new()
		.route(RESOURCE_METADATA, get(resource_metadata))
		.route(SERVER_METADATA, get(server_metadata))
		.route(&format!("{PATH}/register"), post(register))
		.route(&format!("{PATH}/authorize"), get(authorize).post(consent))
		.route(&format!("{PATH}/token"), post(token))
		.with_state(sign_in)
}

/// The `WWW-Authenticate` of a 401 at the MCP endpoint: where to start signing in.
pub(crate) fn challenge(s: &SignIn) -> String {
	format!("Bearer resource_metadata=\"{}{RESOURCE_METADATA}\"", s.panel_origin())
}

async fn resource_metadata(State(s): State<SignIn>) -> Json<Value> {
	let base = format!("{}{PATH}", s.panel_origin());
	Json(json!({ "resource": base, "authorization_servers": [base], "bearer_methods_supported": ["header"], "scopes_supported": SCOPES }))
}

async fn server_metadata(State(s): State<SignIn>) -> Json<Value> {
	let base = format!("{}{PATH}", s.panel_origin());
	Json(json!({
		"issuer": base,
		"authorization_endpoint": format!("{base}/authorize"),
		"token_endpoint": format!("{base}/token"),
		"registration_endpoint": format!("{base}/register"),
		"response_types_supported": ["code"],
		"grant_types_supported": ["authorization_code", "refresh_token"],
		"code_challenge_methods_supported": ["S256"],
		"token_endpoint_auth_methods_supported": ["none"],
		"scopes_supported": SCOPES,
	}))
}

#[derive(Deserialize)]
struct Registration {
	redirect_uris: Vec<String>,
	client_name: Option<String>,
}

async fn register(State(s): State<SignIn>, Json(reg): Json<Registration>) -> Response {
	if reg.redirect_uris.is_empty() || reg.redirect_uris.len() > MAX_REDIRECT_URIS {
		return oauth_error(OauthError::InvalidRedirectUri, &format!("1 to {MAX_REDIRECT_URIS} redirect_uris"));
	}
	if let Some(bad) = reg.redirect_uris.iter().find(|u| !redirect_allowed(u)) {
		return oauth_error(OauthError::InvalidRedirectUri, &format!("{bad}: https, or http on loopback, ≤ {MAX_URI} bytes"));
	}
	if reg.client_name.as_ref().is_some_and(|n| n.chars().count() > MAX_NAME) {
		return oauth_error(OauthError::InvalidClientMetadata, &format!("client_name: ≤ {MAX_NAME} characters"));
	}
	let now = Timestamp::now();
	let id = match s.panel.register_client(&reg.redirect_uris, reg.client_name.as_deref(), now).await {
		Ok(id) => id,
		Err(e) => return internal(&e, "registering an MCP client"),
	};
	let body = json!({
		"client_id": id,
		"client_id_issued_at": now.as_second(),
		"client_name": reg.client_name,
		"redirect_uris": reg.redirect_uris,
		"token_endpoint_auth_method": "none",
		"grant_types": ["authorization_code", "refresh_token"],
		"response_types": ["code"],
	});
	(StatusCode::CREATED, Json(body)).into_response()
}

fn redirect_allowed(uri: &str) -> bool {
	uri.len() <= MAX_URI && url::Url::parse(uri).is_ok_and(|u| u.scheme() == "https" || (u.scheme() == "http" && matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))))
}

#[derive(Deserialize)]
struct AuthorizeQuery {
	response_type: String,
	#[serde(flatten)]
	link: Link,
	code_challenge_method: String,
	state: Option<String>,
	resource: Option<String>,
	decision: Option<Decision>,
	acting: Option<String>,
}

/// The consent page's Cancel; allowing is the form's POST.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Decision {
	Deny,
}

/// Asks the user to confirm; no code is issued here. The client is checked first, so that
/// Cancel and every refusal know where they may send the browser.
async fn authorize(State(s): State<SignIn>, uri: Uri, headers: HeaderMap, q: Result<Query<AuthorizeQuery>, QueryRejection>) -> Response {
	let Ok(Query(q)) = q else {
		return bad_link();
	};
	if q.response_type != "code" || q.code_challenge_method != "S256" || q.resource.as_ref().is_some_and(|r| r.trim_end_matches('/') != format!("{}{PATH}", s.panel_origin())) {
		return bad_link();
	}
	let client = match registered(&s, &q.link).await {
		Ok(c) => c,
		Err(res) => return *res,
	};
	if let Some(Decision::Deny) = q.decision {
		return back(&q.link.redirect_uri, &[("error", "access_denied")], q.state.as_deref());
	}
	let here = uri.path_and_query().expect("a request line has a path").as_str();
	let caller = match signin::check(&s, &headers, Freshness::Cached).await {
		Ok(c) => c,
		Err(r) if r.code() == Code::Unauthenticated => return private(Redirect::to(&format!("/auth/login?return_to={}", signin::encode(here))).into_response()),
		Err(r) => return signin::refused(&s, r),
	};
	if !caller.permissions.may(Own::Credentials) {
		return private(
			Page {
				status: StatusCode::FORBIDDEN,
				title: "Not while viewing as a member",
				message: "Connecting a client is the account's own: stop viewing as them first.",
			}
			.into_response(),
		);
	}
	let subject = match acting(&s, &caller, q.acting.as_deref()).await {
		Ok(subject) => subject,
		Err(res) => return *res,
	};
	let Some(csrf) = s.cookies().get(&headers, cookies::CSRF) else {
		return bad_link();
	};
	let field = |name: &str, value: &str| format!("<input type=\"hidden\" name=\"{name}\" value=\"{}\">", escape(value));
	let fields = [
		field("client_id", &q.link.client_id),
		field("redirect_uri", &q.link.redirect_uri),
		field("code_challenge", &q.link.code_challenge),
		q.state.as_deref().map(|st| field("state", st)).unwrap_or_default(),
		q.acting.as_deref().map(|a| field("acting", a)).unwrap_or_default(),
		field("csrf", csrf),
	]
	.concat();
	let levels = [
		(Approval::Ask, "Ask me first", "it proposes whatever removes or spends, and waits for me"),
		(Approval::Spend, "Spend on its own", "it spends tokens without asking, and asks before it removes anything"),
		(Approval::Act, "Act on its own", "it removes and spends without asking"),
	]
	.map(|(level, name, hint)| {
		let value: &str = level.into();
		// What costs money is spent by a person's decision (README), never by a scope a client asked for.
		let checked = if level == Approval::Ask { " checked" } else { "" };
		format!("<label><input type=\"radio\" name=\"approval\" value=\"{value}\"{checked}> <b>{name}</b>: {hint}</label><br>")
	})
	.concat();
	let client_name = escape(client.name.as_deref().unwrap_or("An MCP client"));
	let body = format!(
		"<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
		 <title>Connect {client_name}</title></head><body><main><h1>{client_name} wants to act as you on Service-Arb</h1>\
		 <p>Signed in as <b>{email}</b>.</p>\
		 <p>It will read and change what you can in the panel{replica}, until you revoke it on your account page.</p>\
		 <p>You will be returned to <code>{redirect}</code>.</p>\
		 <form method=\"post\" action=\"{PATH}/authorize\">{fields}<fieldset><legend>Before it acts</legend>{levels}</fieldset><button>Allow</button> <a href=\"{cancel}\">Cancel</a></form>\
		 </main></body></html>",
		email = escape(&caller.email),
		replica = match subject {
			Some((id, _)) if id == caller.user_id => ", as a replica of your account".to_owned(),
			Some((_, email)) => format!(" in <b>{}</b>'s account, as a replica of it, with your permissions but your own ones", escape(&email)),
			None => String::new(),
		},
		redirect = escape(&q.link.redirect_uri),
		cancel = escape(&format!("{here}&decision=deny")),
	);
	let mut res = private((StatusCode::OK, Html(body)).into_response());
	res.headers_mut().insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(CONSENT_CSP));
	res
}

/// The account a replica grant's `acting` names, with its email: the caller's own, or one they may act in.
async fn acting(s: &SignIn, caller: &Caller, email: Option<&str>) -> Result<Option<(Uuid, String)>, Box<Response>> {
	let Some(email) = email else { return Ok(None) };
	let refused = |message| {
		Box::new(private(
			Page {
				status: StatusCode::FORBIDDEN,
				title: "Not this account",
				message,
			}
			.into_response(),
		))
	};
	let subject = match s.panel.user_by_email(email).await {
		Ok(Ok(id)) => id,
		Ok(Err(_)) => return Err(refused("Nobody of that email has signed in to Service-Arb.")),
		Err(e) => {
			crate::report(&e, "finding a replica's subject");
			return Err(Box::new(bad_link()));
		}
	};
	if subject != caller.user_id && !caller.permissions.may(Members::ActAs) {
		return Err(refused("Opening another's account needs acting as members."));
	}
	Ok(Some((subject, email.to_owned())))
}

/// What an MCP client's link to authorize names, carried on through the consent page.
#[derive(Deserialize)]
struct Link {
	client_id: String,
	redirect_uri: String,
	code_challenge: String,
}

#[derive(Deserialize)]
struct ConsentForm {
	#[serde(flatten)]
	link: Link,
	state: Option<String>,
	csrf: String,
	approval: Approval,
	acting: Option<String>,
}

/// The consent page's POST: the grant, and its code back to the client.
async fn consent(State(s): State<SignIn>, mut headers: HeaderMap, Form(f): Form<ConsentForm>) -> Response {
	let Ok(csrf) = HeaderValue::from_str(&f.csrf) else {
		return bad_link();
	};
	headers.insert(CSRF_HEADER, csrf);
	if !s.cookies().csrf_ok(&headers) {
		return bad_link();
	}
	if let Err(res) = registered(&s, &f.link).await {
		return *res;
	}
	let caller = match signin::check(&s, &headers, Freshness::Cached).await {
		Ok(c) => c,
		Err(r) => return signin::refused(&s, r),
	};
	if !caller.permissions.may(Own::Credentials) {
		return private(
			Page {
				status: StatusCode::FORBIDDEN,
				title: "Not while viewing as a member",
				message: "Connecting a client is the account's own: stop viewing as them first.",
			}
			.into_response(),
		);
	}
	let acting_as = match acting(&s, &caller, f.acting.as_deref()).await {
		Ok(subject) => subject.map(|(id, _)| id),
		Err(res) => return *res,
	};
	let grant = Grant {
		acting_as,
		user_id: caller.user_id,
		client_id: f.link.client_id,
		redirect_uri: f.link.redirect_uri,
		challenge: f.link.code_challenge,
		approval: f.approval,
		permissions: caller.permissions,
		email_verified: caller.email_verified,
	};
	match s.panel.grant(&grant, Timestamp::now()).await {
		Ok(code) => {
			tracing::info!(user_id = %grant.user_id, client_id = grant.client_id, "an MCP client granted");
			back(&grant.redirect_uri, &[("code", &code)], f.state.as_deref())
		}
		Err(e) => {
			crate::report(&e, "granting an MCP client");
			private(
				Page {
					status: StatusCode::INTERNAL_SERVER_ERROR,
					title: "Connecting failed",
					message: "Something went wrong on our side. Try again.",
				}
				.into_response(),
			)
		}
	}
}

#[derive(Deserialize)]
struct TokenForm {
	grant_type: Option<String>,
	client_id: Option<String>,
	code: Option<String>,
	code_verifier: Option<String>,
	redirect_uri: Option<String>,
	refresh_token: Option<String>,
}

async fn token(State(s): State<SignIn>, Form(f): Form<TokenForm>) -> Response {
	let now = Timestamp::now();
	let issued = match f.grant_type.as_deref() {
		Some("authorization_code") => {
			let (Some(client_id), Some(code), Some(verifier), Some(redirect_uri)) = (f.client_id, f.code, f.code_verifier, f.redirect_uri) else {
				return oauth_error(OauthError::InvalidRequest, "client_id, code, code_verifier and redirect_uri");
			};
			let request = TokenRequest {
				code: &code,
				client_id: &client_id,
				redirect_uri: &redirect_uri,
				verifier: &verifier,
			};
			s.panel.redeem(request, now).await
		}
		Some("refresh_token") => {
			let (Some(client_id), Some(refresh)) = (f.client_id, f.refresh_token) else {
				return oauth_error(OauthError::InvalidRequest, "client_id and refresh_token");
			};
			s.panel.refresh(&client_id, &refresh, now).await
		}
		_ => return oauth_error(OauthError::UnsupportedGrantType, "authorization_code or refresh_token"),
	};
	match issued {
		Ok(Some(pair)) => private(Json(pair_json(&pair, now)).into_response()),
		Ok(None) => oauth_error(OauthError::InvalidGrant, "the code or refresh token is spent, expired, revoked, or not this client's"),
		Err(e) => internal(&e, "issuing MCP tokens"),
	}
}

fn pair_json(pair: &Pair, now: Timestamp) -> Value {
	let mut granted = json!({
		"access_token": pair.access.as_str(),
		"token_type": "Bearer",
		"expires_in": pair.access_expires_at.duration_since(now).as_secs(),
		"refresh_token": pair.refresh.as_str(),
	});
	if pair.approval != Approval::Ask {
		granted["scope"] = json!(<&str>::from(pair.approval));
	}
	granted
}

/// The client, when `redirect_uri` is one of its own (a loopback one on any port, RFC 8252 §7.3)
/// and the challenge an S256 one.
async fn registered(
	s: &SignIn,
	Link {
		client_id,
		redirect_uri,
		code_challenge: challenge,
	}: &Link,
) -> Result<Client, Box<Response>> {
	if challenge.len() != 43 || !challenge.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') || !redirect_allowed(redirect_uri) {
		return Err(Box::new(bad_link()));
	}
	let client = match s.panel.client(client_id).await {
		Ok(Some(c)) => c,
		Ok(None) => return Err(Box::new(bad_link())),
		Err(e) => {
			crate::report(&e, "reading an MCP client");
			return Err(Box::new(private(
				Page {
					status: StatusCode::INTERNAL_SERVER_ERROR,
					title: "Connecting failed",
					message: "Something went wrong on our side. Try again.",
				}
				.into_response(),
			)));
		}
	};
	let loopback = |u: &str| {
		let mut u = url::Url::parse(u).expect("checked by redirect_allowed");
		(u.scheme() == "http").then(|| u.set_port(None).map(|()| u).expect("http takes a port"))
	};
	match client
		.redirect_uris
		.iter()
		.any(|u| u == redirect_uri || loopback(u).is_some_and(|u| Some(u) == loopback(redirect_uri)))
	{
		true => Ok(client),
		false => Err(Box::new(bad_link())),
	}
}

fn back(redirect_uri: &str, pairs: &[(&str, &str)], state: Option<&str>) -> Response {
	let mut to = url::Url::parse(redirect_uri).expect("a registered redirect_uri parses");
	to.query_pairs_mut().extend_pairs(pairs).extend_pairs(state.map(|st| ("state", st)));
	private(Redirect::to(to.as_str()).into_response())
}

fn bad_link() -> Response {
	private(
		Page {
			status: StatusCode::BAD_REQUEST,
			title: "Connecting failed",
			message: "This link is not one your MCP client would open, or it expired. Connect again from the client.",
		}
		.into_response(),
	)
}

/// RFC 6749 §5.2's and RFC 7591 §3.2.2's.
#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum OauthError {
	InvalidRedirectUri,
	InvalidClientMetadata,
	UnsupportedGrantType,
	InvalidRequest,
	InvalidGrant,
}

fn oauth_error(error: OauthError, description: &str) -> Response {
	private((StatusCode::BAD_REQUEST, Json(json!({ "error": error, "error_description": description }))).into_response())
}

fn internal(e: &eyre::Report, what: &str) -> Response {
	crate::report(e, what);
	(StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "server_error" }))).into_response()
}

fn escape(s: &str) -> String {
	s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

pub(crate) fn api_routes() -> Vec<ApiRoute> {
	use axum::http::Method as M;
	vec![
		ApiRoute::new(M::GET, "/me/connections", USER.needs(Own::Credentials), connections),
		ApiRoute::new(M::PUT, "/me/connections/{id}", USER.needs(Own::Credentials), set_connection),
		ApiRoute::new(M::DELETE, "/me/connections/{id}", USER.needs(Own::Credentials), revoke_connection),
		ApiRoute::new(M::GET, "/me/keys", USER.needs(Own::Credentials), keys),
		ApiRoute::new(M::POST, "/me/keys", FRESH.needs(Own::Credentials), make_key),
		ApiRoute::new(M::PUT, "/me/keys/{id}", USER.needs(Own::Credentials), set_key),
		ApiRoute::new(M::DELETE, "/me/keys/{id}", USER.needs(Own::Credentials), revoke_key),
	]
}

/// An MCP client the caller connected, live until they revoke it.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "Connection")]
pub(crate) struct ConnectionDto {
	id: Uuid,
	/// The name the client registered under.
	client: Option<String>,
	#[schemars(with = "String")]
	approval: Approval,
	/// RFC 3339.
	connected_at: String,
	/// RFC 3339: its last refresh.
	used_at: String,
}

impl From<Connection> for ConnectionDto {
	fn from(c: Connection) -> Self {
		Self {
			id: c.id,
			client: c.client,
			approval: c.approval,
			connected_at: c.connected_at.to_string(),
			used_at: c.used_at.to_string(),
		}
	}
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "Connections")]
pub(crate) struct ConnectionsDto {
	connections: Vec<ConnectionDto>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetConnection {
	#[schemars(with = "String")]
	approval: Approval,
}

/// A connection or a key is its person's to change, from their own page: never through one.
fn by_its_person(caller: &Caller) -> Result<(), Refusal<Code>> {
	match caller.granted {
		Some(_) => Err(Refusal::new(Code::Forbidden, "connections and keys are changed from the account page, not through one")),
		None => Ok(()),
	}
}

/// The MCP clients the caller connected, newest first.
async fn connections(State(panel): State<Panel>, Extension(caller): Extension<Caller>) -> ApiResult<Json<ConnectionsDto>> {
	by_its_person(&caller)?;
	let connections = panel.grants_of(caller.user_id).await?.into_iter().map(ConnectionDto::from).collect();
	Ok(Json(ConnectionsDto { connections }))
}

/// Sets what a connection does without asking. 404 none of the caller's.
async fn set_connection(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Ids(Id { id }): Ids<Id<Uuid>>, Body(b): Body<SetConnection>) -> ApiResult<NoContent> {
	by_its_person(&caller)?;
	if !panel.set_approval(caller.user_id, id, b.approval).await? {
		return Err(Refusal::new(Code::NotFound, "no such connection"));
	}
	tracing::info!(user_id = %caller.user_id, grant = %id, approval = <&str>::from(b.approval), "a connection's level set");
	Ok(NoContent)
}

/// Revokes a connection: its client signs in again to come back. 404 none of the caller's.
async fn revoke_connection(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Ids(Id { id }): Ids<Id<Uuid>>) -> ApiResult<NoContent> {
	by_its_person(&caller)?;
	if !panel.revoke_grant(caller.user_id, id, Timestamp::now()).await? {
		return Err(Refusal::new(Code::NotFound, "no such connection"));
	}
	tracing::info!(user_id = %caller.user_id, grant = %id, "a connection revoked");
	Ok(NoContent)
}

/// A personal API key, never the key itself.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "ApiKey")]
pub(crate) struct KeyDto {
	id: Uuid,
	name: String,
	/// The key's last four characters.
	tail: String,
	#[schemars(with = "String")]
	approval: Approval,
	/// RFC 3339.
	created_at: String,
	/// RFC 3339; none, never used.
	used_at: Option<String>,
}

impl From<sa_panel::keys::Key> for KeyDto {
	fn from(k: sa_panel::keys::Key) -> Self {
		Self {
			id: k.id,
			name: k.name,
			tail: k.tail,
			approval: k.approval,
			created_at: k.created_at.to_string(),
			used_at: k.used_at.map(|t| t.to_string()),
		}
	}
}

#[derive(JsonSchema, Serialize)]
#[schemars(rename = "ApiKeys")]
pub(crate) struct KeysDto {
	keys: Vec<KeyDto>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct NewKey {
	name: String,
	#[schemars(with = "String")]
	approval: Approval,
}

/// A key just made: `key` is answered this once.
#[derive(JsonSchema, Serialize)]
#[schemars(rename = "MadeApiKey")]
pub(crate) struct MadeKeyDto {
	#[serde(flatten)]
	made: KeyDto,
	/// `Authorization: Bearer <key>` on `/api/v1`, a service's API and `/mcp`, as its person.
	key: String,
}

/// The caller's API keys, newest first.
async fn keys(State(panel): State<Panel>, Extension(caller): Extension<Caller>) -> ApiResult<Json<KeysDto>> {
	by_its_person(&caller)?;
	let keys = panel.keys_of(caller.user_id).await?.into_iter().map(KeyDto::from).collect();
	Ok(Json(KeysDto { keys }))
}

/// Makes an API key, its person's own bearer held by `approval` as a connection is: the key is in this answer
/// alone. 400 for a name empty or past 100 characters.
async fn make_key(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Body(b): Body<NewKey>) -> ApiResult<Json<MadeKeyDto>> {
	by_its_person(&caller)?;
	let name = b.name.trim();
	if name.is_empty() || name.chars().count() > MAX_KEY_NAME {
		return Err(Refusal::new(Code::BadRequest, format!("a key's name: 1 to {MAX_KEY_NAME} characters")));
	}
	let new = sa_panel::keys::NewKey {
		user_id: caller.user_id,
		name,
		approval: b.approval,
		permissions: &caller.permissions,
		email_verified: caller.email_verified,
	};
	let (made, key) = panel.make_key(new, Timestamp::now()).await?;
	tracing::info!(user_id = %caller.user_id, key = %made.id, "an API key made");
	Ok(Json(MadeKeyDto {
		made: made.into(),
		key: key.to_string(),
	}))
}

/// Sets what a key does without asking. 404 none of the caller's.
async fn set_key(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Ids(Id { id }): Ids<Id<Uuid>>, Body(b): Body<SetConnection>) -> ApiResult<NoContent> {
	by_its_person(&caller)?;
	if !panel.set_key_approval(caller.user_id, id, b.approval).await? {
		return Err(Refusal::new(Code::NotFound, "no such key"));
	}
	tracing::info!(user_id = %caller.user_id, key = %id, approval = <&str>::from(b.approval), "an API key's level set");
	Ok(NoContent)
}

/// Revokes a key: whatever holds it is refused from now on. 404 none of the caller's.
async fn revoke_key(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Ids(Id { id }): Ids<Id<Uuid>>) -> ApiResult<NoContent> {
	by_its_person(&caller)?;
	if !panel.revoke_key(caller.user_id, id, Timestamp::now()).await? {
		return Err(Refusal::new(Code::NotFound, "no such key"));
	}
	tracing::info!(user_id = %caller.user_id, key = %id, "an API key revoked");
	Ok(NoContent)
}
