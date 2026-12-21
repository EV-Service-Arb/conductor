//! The front end: the Next static export (`frontend/`, `npm run build` → `out/`), served from
//! `PANEL_WEB_DIR` on the same origin as `/api` and `/auth`, behind every route of its own.
//!
//! ```text
//! /api, /auth, /health, /grafana,  never the front end: a route of theirs, else a JSON 404
//! /cabinet, the forward's prefixes
//! a view (`View::parse` takes it) the one page, index.html
//! a file                           itself
//! anything else                    404.html, status 404
//! ```
//!
//! Files are read by tower-http's `ServeDir`, which refuses any path that would leave the
//! directory (`..`, a drive or a root component, encoded or not) before touching the disk.
//!
//! Headers: `/_next/static/*` is content-hashed, so `immutable` for a year; everything else
//! `no-cache`, and every HTML page the policy below. Its violations come back to `POST /api/csp`.

use std::{
	collections::BTreeSet,
	io,
	path::{Path, PathBuf},
};

use axum::{
	Router,
	body::{Body, Bytes},
	extract::{DefaultBodyLimit, Request},
	http::{HeaderValue, StatusCode, Uri, header},
	response::{IntoResponse, Response},
	routing::post,
};
use base64::Engine;
use ev_lib::{api::Refusal, views::Views};
use eyre::WrapErr;
use sha2::{Digest, Sha256};
use tower_http::{
	services::{ServeDir, ServeFile},
	set_status::SetStatus,
};

use crate::{api::Code, http::Limits, view::View};

/// Where the pages load scripts from besides this origin: the platform's elements by their
/// directories (concierge's: the account chip, sign-in, step-up; banking's: the wallet), never the
/// platform's whole origin, Turnstile, and Maps JS.
const SCRIPT_SOURCES: &str = "https://evinvest.ltd/mfe/concierge/ https://evinvest.ltd/mfe/banking/ https://challenges.cloudflare.com https://maps.googleapis.com";

/// The Trusted Types policies a page may create, each its element's or library's own: none is a pass-through
/// 'default', and none may be created twice.
const POLICIES: &str = "panel-mfe evinvest-mfe concierge-turnstile sites-wallet-bundle banking-remote-element tilers-react nextjs#bundler @googlemaps/js-api-loader google-maps-api-loader google-maps-api#html lit-html";

/// Where a violation is reported.
const REPORTS: &str = "/api/csp";

/// Where the build puts what it names by content hash.
const HASHED: &str = "/_next/static/";

/// The export's files.
#[derive(Clone, Debug)]
pub struct Files {
	dir: ServeDir<SetStatus<ServeFile>>,
	/// Built once at boot from the export's inline scripts.
	csp: HeaderValue,
}
impl Files {
	/// The export in `dir`; it must hold `index.html` and `404.html`, so a wrong path fails the
	/// boot rather than every page.
	pub fn try_new(dir: &Path) -> eyre::Result<Self> {
		for page in ["index.html", "404.html"] {
			let path = dir.join(page);
			eyre::ensure!(path.is_file(), "PANEL_WEB_DIR {} has no {page}: not a build of frontend/", dir.display());
		}
		let csp = HeaderValue::from_str(&csp(&inline_scripts(dir)?)).expect("the policy is ASCII without control characters");
		let dir = ServeDir::new(dir).append_index_html_on_directories(true).not_found_service(ServeFile::new(dir.join("404.html")));
		Ok(Self { dir, csp })
	}
}

/// `app`, with the front end answering whatever none of its routes does.
pub fn serve(app: Router, files: Files) -> Router {
	app.fallback(move |req: Request| page(files.clone(), req))
}

/// The pages' policy (docs/spec/wallet.md): banking's money forms run in this page, so no script
/// runs here but this origin's, the export's inline ones by hash (a client-side navigation keeps the
/// first page's policy, so every page admits all of them), and [`SCRIPT_SOURCES`].
/// review_archive's dashboard is wasm; Maps draws in `blob:` workers.
// r[impl wallet.scripts]
fn csp(inline: &BTreeSet<String>) -> String {
	let hashes: String = inline.iter().map(|h| format!(" '{h}'")).collect();
	format!(
		"script-src 'self'{hashes} 'wasm-unsafe-eval' {SCRIPT_SOURCES}; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; \
		 frame-ancestors 'none'; form-action 'self'; require-trusted-types-for 'script'; trusted-types {POLICIES}; report-uri {REPORTS}"
	)
}

/// `sha256-<base64>` of every inline `<script>` (one without `src`) of the export's pages.
fn inline_scripts(dir: &Path) -> eyre::Result<BTreeSet<String>> {
	let mut pages = Vec::new();
	let mut dirs = vec![dir.to_path_buf()];
	while let Some(d) = dirs.pop() {
		for entry in std::fs::read_dir(&d).wrap_err_with(|| format!("reading {}", d.display()))? {
			let path: PathBuf = entry.wrap_err_with(|| format!("reading {}", d.display()))?.path();
			if path.is_dir() {
				dirs.push(path);
			} else if path.extension().is_some_and(|e| e == "html") {
				pages.push(path);
			}
		}
	}
	let mut hashes = BTreeSet::new();
	for page in pages {
		let html = std::fs::read_to_string(&page).wrap_err_with(|| format!("reading {}", page.display()))?;
		for script in inline_bodies(&html).wrap_err_with(|| format!("the scripts of {}", page.display()))? {
			hashes.insert(format!("sha256-{}", base64::engine::general_purpose::STANDARD.encode(Sha256::digest(script.as_bytes()))));
		}
	}
	Ok(hashes)
}

/// The text of each `<script>` without a `src`, as the browser hashes it (a script's text is
/// raw: no entity is decoded in it).
fn inline_bodies(html: &str) -> eyre::Result<Vec<&str>> {
	let lower = html.to_ascii_lowercase();
	let mut bodies = Vec::new();
	let mut at = 0;
	while let Some(open) = lower[at..].find("<script").map(|i| at + i) {
		let name_end = open + "<script".len();
		if !lower[name_end..].starts_with(|c: char| c == '>' || c.is_ascii_whitespace()) {
			at = name_end;
			continue;
		}
		let tag_end = lower[name_end..].find('>').map(|i| name_end + i).ok_or_else(|| eyre::eyre!("a <script> tag never closes"))?;
		let close = lower[tag_end..].find("</script").map(|i| tag_end + i).ok_or_else(|| eyre::eyre!("a <script> never ends"))?;
		let has_src = lower[name_end..tag_end].split(|c: char| c.is_ascii_whitespace()).any(|a| a == "src" || a.starts_with("src="));
		if !has_src {
			bodies.push(&html[tag_end + 1..close]);
		}
		at = close;
	}
	Ok(bodies)
}

/// `POST /api/csp`: a browser's report of what a page's policy refused (or, report-only, would
/// have), told to Sentry. Open: a browser sends it without the session.
pub(crate) fn report_routes(limits: &Limits) -> Router {
	let routes = Router::new().route(REPORTS, post(reported)).layer(DefaultBodyLimit::max(16 * 1024));
	crate::http::bounded(routes, limits.auth_concurrent, limits.auth_timeout)
}

/// `application/csp-report` (`report-uri`): `{"csp-report": {…}}`.
async fn reported(body: Bytes) -> StatusCode {
	let Ok(report) = serde_json::from_slice::<serde_json::Value>(&body) else {
		return StatusCode::BAD_REQUEST;
	};
	let r = &report["csp-report"];
	if !r.is_object() {
		return StatusCode::BAD_REQUEST;
	}
	let field = |k: &str| r[k].as_str().unwrap_or("?").to_owned(); // a browser leaves out what it does not know
	let disposition = field("disposition");
	let directive = if r["effective-directive"].is_string() {
		field("effective-directive")
	} else {
		field("violated-directive")
	};
	crate::report(
		&eyre::eyre!(
			"{disposition}: {directive} refused {} ({}:{}) on {}",
			field("blocked-uri"),
			field("source-file"),
			r["line-number"],
			field("document-uri").split(['?', '#']).next().expect("split yields one at least"),
		),
		"a page's policy",
	);
	StatusCode::NO_CONTENT
}

/// The origin's prefixes are the API side's, whether or not a route of theirs is mounted: an
/// unknown path below one is a JSON 404, never the front end's page.
fn reserved(path: &str) -> bool {
	crate::forward::paths().any(|p| p.covers(path))
}

async fn page(mut files: Files, mut req: Request) -> Response {
	if reserved(req.uri().path()) {
		return dressed(Refusal::new(Code::NotFound, "not found").into_response(), false, &files.csp);
	}
	let asked = req.uri().path_and_query().map_or(req.uri().path(), |pq| pq.as_str());
	// bookmarks of the archive from before Profile History held it
	if let Some(below) = asked.strip_prefix("/reviews/archive").filter(|b| b.is_empty() || b.starts_with(['/', '?'])) {
		return axum::response::Redirect::permanent(&format!("/history/reviews{below}")).into_response();
	}
	if View::parse(asked).is_ok() {
		*req.uri_mut() = Uri::from_static("/");
	}
	let hashed = req.uri().path().starts_with(HASHED);
	// Every file in the image has the Nix store's mtime, 1970, and ServeDir's ETag is mtime and size:
	// revalidating by either keeps a browser on the previous release's HTML (one of the same size),
	// whose chunks are gone. So nothing is revalidated — the HTML is small, and the rest is hashed.
	for h in [header::IF_MODIFIED_SINCE, header::IF_UNMODIFIED_SINCE, header::IF_NONE_MATCH, header::IF_MATCH] {
		req.headers_mut().remove(h);
	}
	match files.dir.try_call(req).await {
		Ok(res) => dressed(res.map(Body::new), hashed, &files.csp),
		Err(e) => failed(&e, &files.csp),
	}
}

fn failed(e: &io::Error, csp: &HeaderValue) -> Response {
	crate::report(&eyre::eyre!("{e}"), "serving the front end");
	dressed(StatusCode::INTERNAL_SERVER_ERROR.into_response(), false, csp)
}

fn dressed(mut res: Response, hashed: bool, csp: &HeaderValue) -> Response {
	let ok = res.status().is_success();
	let h = res.headers_mut();
	h.remove(header::LAST_MODIFIED);
	h.remove(header::ETAG);
	h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
	// the origin, never the path, to other origins: Maps JS checks its referrer-restricted key by it
	h.insert(header::REFERRER_POLICY, HeaderValue::from_static("strict-origin-when-cross-origin"));
	let html = h.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with("text/html"));
	let cache = match (html, hashed && ok) {
		(true, _) => "no-cache, no-transform", // Cloudflare injects no script of its own into a page it may not transform (r[wallet.scripts])
		(false, true) => "public, max-age=31536000, immutable",
		(false, false) => "no-cache",
	};
	h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
	if html {
		h.insert(header::CONTENT_SECURITY_POLICY, csp.clone());
	}
	res
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn reserved_prefixes_are_whole_segments() {
		for p in [
			"/api", "/api/", "/api/v1/nope", "/auth/x", "/health", "/grafana", "/grafana/d/1", "/cabinet", "/cabinet/mfe/x.js", "/mfe/banking/x.js",
		] {
			assert!(reserved(p), "{p}");
		}
		for p in [
			"/",
			"/apiary/",
			"/authors",
			"/healthy",
			"/cabinets",
			"/leads/",
			"/_next/static/a.js",
			"/history/reviews",
			"/history/reviews/gmails/3",
			"/sites/leads",
		] {
			assert!(!reserved(p), "{p}");
		}
		for p in ["/mfe/review_archive/x.js", "/mfe/sites/mfe-sites.js", "/api/sites/leads", "/api/playbook/search"] {
			assert!(reserved(p), "{p}");
		}
	}
}
