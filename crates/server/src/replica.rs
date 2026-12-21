//! A profile replica (docs/ARCHITECTURE.md, Profile replica). Upstream's side: the caller's slice, what this build is
//! at, the rows a replica pushes. A replica's own: what does not sync, what waits, what upstream did not take.

use std::path::Path;

use axum::{
	Extension, Json,
	extract::{DefaultBodyLimit, Request, State},
	http::{StatusCode, header},
	response::{IntoResponse, NoContent, Response},
	routing::{MethodFilter, MethodRouter, on},
};
use ev_lib::api::{Body, JsonSchema, Refusal};
use sa_auth::Queries;
use sa_panel::{
	Panel,
	replica::{Push, SectionAsked},
	store::replica::{Applied, Head, Section},
	wallet::{Asked, Taken},
};
use sa_wire::prices::Start;
use serde::Deserialize;

use crate::{
	api::{ApiResult, Code},
	forward::{DROPPED_DOWN, DROPPED_UP, escapes, strip},
	http::{ApiRoute, ApiState, SLOW, USER},
	kit::{Format, Payload},
	signin::Caller,
};

/// A push's rows, a photo's bytes among them.
const MAX_PUSH: usize = 64 * 1024 * 1024;

/// Links this machine to upstream's account of `profile` through the browser (OAuth with PKCE on a loopback
/// redirect): a replica grant, its refresh token written to `file` (0600).
pub async fn link(upstream: &url::Url, profile: &str, file: &Path) -> eyre::Result<()> {
	use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
	use eyre::WrapErr;
	use sha2::Digest;
	use tokio::io::{AsyncReadExt, AsyncWriteExt};

	let _ = rustls::crypto::ring::default_provider().install_default(); //IGNORED_ERROR: Err is "a provider is already installed", which is all reqwest needs
	let http = reqwest::Client::builder().timeout(std::time::Duration::from_secs(60)).build()?;
	let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.wrap_err("a loopback port for the redirect")?;
	let redirect = format!("http://127.0.0.1:{}/callback", listener.local_addr()?.port());
	let registered: serde_json::Value = http
		.post(upstream.join("/mcp/register")?)
		.json(&serde_json::json!({ "redirect_uris": [redirect], "client_name": "Profile replica" }))
		.send()
		.await?
		.error_for_status()
		.wrap_err("registering with upstream")?
		.json()
		.await?;
	let client_id = registered["client_id"].as_str().ok_or_else(|| eyre::eyre!("upstream registered no client_id"))?.to_owned();
	let verifier = sa_panel::session::random_token()?;
	let challenge = URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(verifier.as_bytes()));
	let state = sa_panel::session::random_token()?;
	let mut authorize = upstream.join("/mcp/authorize")?;
	authorize
		.query_pairs_mut()
		.append_pair("response_type", "code")
		.append_pair("client_id", &client_id)
		.append_pair("redirect_uri", &redirect)
		.append_pair("code_challenge", &challenge)
		.append_pair("code_challenge_method", "S256")
		.append_pair("state", &state)
		.append_pair("acting", profile);
	eprintln!("opening {authorize}");
	let mut opener = tokio::process::Command::new("xdg-open").arg(authorize.as_str()).spawn().wrap_err("xdg-open")?;
	let (mut socket, _) = tokio::time::timeout(std::time::Duration::from_secs(600), listener.accept())
		.await
		.map_err(|_| eyre::eyre!("no answer from the browser within 10 minutes: link again"))?
		.wrap_err("waiting for the browser")?;
	let mut buf = vec![0; 8192];
	let n = socket.read(&mut buf).await?;
	let request = String::from_utf8_lossy(&buf[..n]);
	let target = request.split_whitespace().nth(1).ok_or_else(|| eyre::eyre!("the browser sent no request line"))?;
	let back = url::Url::parse(&format!("http://127.0.0.1{target}"))?;
	let param = |name: &str| back.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned());
	let answer = |body: &str| format!("HTTP/1.1 200 OK\r\ncontent-type: text/plain\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
	if param("state").as_deref() != Some(state.as_str()) {
		socket.write_all(answer("Linking failed: the state does not match.").as_bytes()).await?;
		eyre::bail!("the redirect's state is not ours");
	}
	let Some(code) = param("code") else {
		socket.write_all(answer("Linking refused.").as_bytes()).await?;
		eyre::bail!("upstream refused: {}", param("error").unwrap_or_default());
	};
	socket.write_all(answer("Linked: close this tab.").as_bytes()).await?;
	drop(socket);
	eyre::ensure!(opener.wait().await.wrap_err("xdg-open")?.success(), "xdg-open failed");
	let tokens: sa_panel::replica::Tokens = http
		.post(upstream.join("/mcp/token")?)
		.form(&[
			("grant_type", "authorization_code"),
			("client_id", &client_id),
			("code", &code),
			("code_verifier", &verifier),
			("redirect_uri", &redirect),
		])
		.send()
		.await?
		.error_for_status()
		.wrap_err("redeeming the code")?
		.json()
		.await?;
	let me: serde_json::Value = http
		.get(upstream.join("/api/v1/me")?)
		.bearer_auth(&tokens.access_token)
		.send()
		.await?
		.error_for_status()
		.wrap_err("asking upstream who this is")?
		.json()
		.await?;
	let subject = me["user_id"].as_str().ok_or_else(|| eyre::eyre!("upstream's /me has no user_id"))?.parse()?;
	sa_panel::replica::Link {
		origin: upstream.clone(),
		client_id,
		refresh: tokens.refresh_token,
		subject,
	}
	.write(file)
}

/// Pulls the linked account's slice into `db` (absent), and writes whom a dev sign-in is to `who`: the actor's email,
/// and the permissions it lends (`PANEL_DEV_SIGN_IN`'s list). The caller opens `db` next, migrating it, and
/// installs the replica on it.
pub async fn pull(upstream: &sa_panel::replica::Upstream, db: &Path, who: &Path) -> eyre::Result<()> {
	use eyre::WrapErr;
	eyre::ensure!(!db.exists(), "{} exists: a profile's state is pulled once", db.display());
	let me: serde_json::Value = upstream.get("/me").await?.json().await.wrap_err("upstream's /me")?;
	let email = me["acting"]["email"]
		.as_str()
		.or(me["email"].as_str())
		.ok_or_else(|| eyre::eyre!("upstream's /me has no email"))?;
	let permissions: Vec<&str> = me["permissions"]
		.as_array()
		.ok_or_else(|| eyre::eyre!("upstream's /me has no permissions"))?
		.iter()
		.filter_map(serde_json::Value::as_str)
		.collect();
	let slice = upstream.get("/replica").await?.bytes().await.wrap_err("upstream's slice")?;
	tokio::fs::write(db, &slice).await.wrap_err_with(|| format!("writing {}", db.display()))?;
	tokio::fs::write(who, serde_json::to_vec_pretty(&serde_json::json!({ "email": email, "permissions": permissions.join(",") }))?)
		.await
		.wrap_err_with(|| format!("writing {}", who.display()))?;
	tracing::info!(subject = me["email"].as_str(), actor = email, bytes = slice.len(), "pulled");
	Ok(())
}

pub(crate) fn routes() -> Vec<ApiRoute> {
	use axum::http::Method as M;
	vec![
		ApiRoute::new(M::GET, "/replica/head", USER, head),
		ApiRoute::new(M::GET, "/replica", SLOW, slice),
		ApiRoute::new(M::POST, "/replica/push", SLOW, push).layer(|h| h.layer(DefaultBodyLimit::max(MAX_PUSH))),
		ApiRoute::new(M::POST, "/replica/section", SLOW, section),
		ApiRoute::new(M::GET, "/replica/state", USER, state),
		ApiRoute::new(M::PUT, "/replica/accepted", USER, accept),
		ApiRoute::new(M::POST, "/replica/conflicts", USER, resolve),
		ApiRoute::new(M::GET, "/replica/prices", USER, replica_prices),
		ApiRoute::new(M::POST, "/replica/spend", USER, replica_spend),
		ApiRoute::new(M::GET, "/replica/queries", SLOW.needs(Queries::Sync), queries_index),
		ApiRoute::new(M::POST, "/replica/queries/export", SLOW.needs(Queries::Sync), queries_export).layer(|h| h.layer(DefaultBodyLimit::max(MAX_PUSH))),
		ApiRoute::new(M::POST, "/replica/queries/import", SLOW.needs(Queries::Sync), queries_import).layer(|h| h.layer(DefaultBodyLimit::max(MAX_PUSH))),
	]
}

/// Every item's price a unit, in millionths of a dollar: what a replica checks its reach by.
async fn replica_prices(State(panel): State<Panel>) -> ApiResult<Json<Vec<(sa_wire::prices::Item, i64)>>> {
	Ok(Json(panel.replica_prices().await?))
}

/// A replica's spend, priced here and taken from the subject's money as whoever started it there (an actor's
/// never their own); 402 for one refused whole, 403 for any caller but a replica grant.
async fn replica_spend(State(panel): State<Panel>, Extension(caller): Extension<Caller>, headers: axum::http::HeaderMap, Body(b): Body<Asked>) -> ApiResult<Json<Taken>> {
	let token = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "));
	let replica = match token {
		Some(token) => panel.bearer(token, jiff::Timestamp::now()).await?.is_some_and(|g| g.acting_as.is_some()),
		None => false,
	};
	if !replica {
		return Err(Refusal::new(Code::Forbidden, "only a profile replica's grant spends through upstream"));
	}
	let start = if caller.actor.is_some() { Start::Automation } else { b.start };
	let how = b.how;
	let taken = panel.replica_spend(caller.user_id, Asked { start, ..b }, jiff::Timestamp::now()).await??;
	tracing::info!(subject = %caller.user_id, actor = caller.actor.as_ref().map(|a| a.sub.as_str()), ?start, ?how, value = taken.value, "a replica's spend");
	Ok(Json(taken))
}

/// JSON lines.
pub(crate) struct JsonLines;

impl Format for JsonLines {
	const CACHE: &'static str = "no-store";
	const DESCRIPTION: &'static str = "JSON lines.";
	const MIME: &'static str = "application/jsonl";
}

/// Every version of an answer the queries cache holds, a line `[scheme, key, fetched_at]` each.
async fn queries_index(State(panel): State<Panel>) -> ApiResult<Payload<JsonLines>> {
	Ok(Payload(panel.store().queries_index_lines().await?, JsonLines))
}

/// The versions held that the index in the body lacks, a gop one with the node it was first asked from.
async fn queries_export(State(panel): State<Panel>, index: axum::body::Bytes) -> ApiResult<Payload<JsonLines>> {
	Ok(Payload(panel.store().queries_lacking(&index).await?, JsonLines))
}

/// An export's lines, each kept as of its own `fetched_at`: how many.
async fn queries_import(State(panel): State<Panel>, Extension(caller): Extension<Caller>, lines: axum::body::Bytes) -> ApiResult<Json<usize>> {
	let kept = panel.store().queries_take(&lines).await?;
	tracing::info!(actor = %caller.person(), versions = kept, "a queries cache's import");
	Ok(Json(kept))
}

/// What this conductor is built from and at: a replica diffs its migrations with these.
async fn head(State(panel): State<Panel>) -> ApiResult<Json<Head>> {
	Ok(Json(panel.replica_head().await?))
}

/// A SQLite file.
pub(crate) struct Sqlite;

impl Format for Sqlite {
	const CACHE: &'static str = "no-store";
	const DESCRIPTION: &'static str = "A SQLite file.";
	const MIME: &'static str = "application/vnd.sqlite3";
}

/// The caller's slice of the conductor's database, at this build's schema: their own rows, what everyone shares,
/// nothing secret.
async fn slice(State(panel): State<Panel>, Extension(caller): Extension<Caller>) -> ApiResult<Payload<Sqlite>> {
	tracing::info!(subject = %caller.user_id, actor = caller.actor.as_ref().map(|a| a.sub.as_str()), "a replica's slice");
	use eyre::WrapErr;
	let to = std::env::temp_dir().join(format!("sa-replica-{}.db", uuid::Uuid::now_v7()));
	let read = async {
		panel.replica_slice(caller.user_id, Some(caller.person()).filter(|p| *p != caller.user_id), &to).await?;
		tokio::fs::read(&to).await.wrap_err("reading the slice")
	}
	.await;
	if to.exists() {
		tokio::fs::remove_file(&to).await.wrap_err("removing a slice")?;
	}
	Ok(Payload(read?, Sqlite))
}

/// A replica's rows, each applied alone as the caller's, against its base; 409 when the replica saw other
/// migrations than this build's: it reads `/replica/head` again.
async fn push(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Body(b): Body<Push>) -> ApiResult<Json<Vec<Applied>>> {
	let rows = b.rows.len();
	let applied = panel
		.replica_push(caller.user_id, b)
		.await?
		.ok_or_else(|| Refusal::new(Code::Conflict, "upstream moved: read its head again"))?;
	tracing::info!(subject = %caller.user_id, actor = caller.actor.as_ref().map(|a| a.sub.as_str()), rows, "a replica's push");
	Ok(Json(applied))
}

/// Every row of a section the caller's replica holds, as it is here: what it takes in place of its own. 400 for a
/// table in no section that syncs.
async fn section(State(panel): State<Panel>, Extension(caller): Extension<Caller>, Body(b): Body<SectionAsked>) -> ApiResult<Json<Section>> {
	let section = panel
		.replica_section(caller.user_id, &b.tbl)
		.await?
		.ok_or_else(|| Refusal::new(Code::BadRequest, "no section that syncs"))?;
	Ok(Json(section))
}

fn replica(panel: &Panel) -> Result<&sa_panel::replica::Upstream, Refusal<Code>> {
	panel.upstream().ok_or_else(|| Refusal::new(Code::NotFound, "this conductor is no replica"))
}

/// What does not sync, what waits to go up, what upstream did not take. 404 on a conductor that is no replica.
async fn state(State(panel): State<Panel>) -> ApiResult<Json<sa_panel::replica::State>> {
	Ok(Json(replica(&panel)?.state(panel.store()).await?))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Accepted {
	tables: Vec<String>,
}

/// Agrees to write tables that do not sync: their writes stay on this machine. 409 for one that syncs.
async fn accept(State(panel): State<Panel>, Body(b): Body<Accepted>) -> ApiResult<NoContent> {
	if !replica(&panel)?.accept(panel.store(), &b.tables).await? {
		return Err(Refusal::new(Code::Conflict, "that table syncs"));
	}
	tracing::info!(tables = ?b.tables, "writing tables that do not sync");
	Ok(NoContent)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Resolve {
	tbl: String,
	pk: String,
	/// Upstream's row replaces this one; else this one goes up again over it.
	take: bool,
}

/// Resolves a row upstream did not take. 404 for none such.
async fn resolve(State(panel): State<Panel>, Body(b): Body<Resolve>) -> ApiResult<NoContent> {
	if !replica(&panel)?.resolve(panel.store(), &b.tbl, &b.pk, b.take).await? {
		return Err(Refusal::new(Code::NotFound, "no such conflict"));
	}
	Ok(NoContent)
}

/// `r` on a replica: its gate here, then upstream's own answer (docs/ARCHITECTURE.md, Profile replica).
pub(crate) fn upstream_row(r: &ApiRoute) -> MethodRouter<ApiState> {
	use ev_lib::api::Guard;
	let guard = r.guard;
	on(
		MethodFilter::try_from(r.method.clone()).expect("routes name standard methods"),
		move |State(s): State<ApiState>, req: Request| async move {
			let (mut parts, body) = req.into_parts();
			if let Err(refused) = guard.admit(&mut parts, &s).await {
				return refused.into_response();
			}
			proxy(&s.sign_in.panel, "/api/v1", Request::from_parts(parts, body)).await
		},
	)
}

/// `req`, under `base` on upstream as the link's account: streamed both ways, nothing of this side's sign-in going up.
pub(crate) async fn proxy(panel: &Panel, base: &str, req: Request) -> Response {
	let upstream = panel.upstream().expect("mounted on a replica alone");
	let (mut parts, body) = req.into_parts();
	let path = format!("{base}{}", parts.uri.path_and_query().map_or(parts.uri.path(), |p| p.as_str()));
	if escapes(parts.uri.path()) {
		return Refusal::new(Code::BadRequest, "not a forwardable path").into_response();
	}
	strip(&mut parts.headers, &DROPPED_UP);
	for h in [header::HOST, header::AUTHORIZATION] {
		parts.headers.remove(h);
	}
	parts.headers.remove(sa_wire::prices::KEY_HEADER);
	let sent = async {
		upstream
			.to(parts.method, &path)
			.await?
			.headers(parts.headers)
			.body(reqwest::Body::wrap_stream(body.into_data_stream()))
			.send()
			.await
			.map_err(eyre::Report::from)
	};
	let res = match sent.await {
		Ok(res) => res,
		Err(e) => {
			tracing::warn!(error = format!("{e:#}"), path, "upstream did not answer");
			return Refusal::new(Code::BadGateway, format!("upstream did not answer: {e:#}")).into_response();
		}
	};
	// upstream refusing the link is no sign-out here
	if res.status() == StatusCode::UNAUTHORIZED {
		return Refusal::new(Code::BadGateway, "upstream refused the link: link again (`panel replica link`)").into_response();
	}
	let mut down = Response::builder().status(res.status());
	let mut headers = res.headers().clone();
	strip(&mut headers, &DROPPED_DOWN);
	*down.headers_mut().expect("a fresh builder") = headers;
	down.body(axum::body::Body::from_stream(res.bytes_stream())).expect("a status and headers upstream sent")
}
