//! The environment: secrets and the deployment profile. Where to listen is a flag.

use std::path::{Path, PathBuf};

use eyre::WrapErr;
use sa_alerts::Locale;
use sa_auth::{Catalog, PermissionSet};
use sa_core::{prices::Provider, tokens::Renewal};
use sa_panel::seal::DataKey;
use social_networks_adapters::notify::email::Smtp;

/// The peers' in-cluster origins, by variable: the services the forward reaches. The flake's `consumes`.
pub const CONSUMED: [&str; 3] = ["PANEL_SITES_URL", "PANEL_REVIEW_ARCHIVE_URL", "PANEL_PLAYBOOK_URL"];

ev_lib::settings! {
	/// Each secret is needed only by what uses it; a missing one fails that, with an error
	/// naming it, rather than the boot — except in production, where the only thing this
	/// binary runs is `serve`, which needs both.
	pub struct Settings {
		/// The panel's SQLite file, e.g. `/data/panel.db` (the image's, on the pod's volume,
		/// replicated by litestream). Created if missing and migrated on open, by whichever
		/// command opens it. A path, not a secret.
		#[required_in("production")]
		panel_db_path: Option<String>,
		/// The queries cache's history, every version of an answer but the latest, e.g.
		/// `/data/queries_history.db`: a file of its own, so a copy of PANEL_DB_PATH needs none of it.
		/// Created and migrated with it.
		#[required_in("production")]
		panel_history_db_path: Option<String>,
		/// 64 hex characters: the key PII and the sources' HMAC secrets are sealed with
		/// (`panel gen-data-key` makes one). Losing it loses both; changing it strands them.
		#[secret]
		#[required_in("production")]
		panel_data_key: Option<String>,
		/// Unset: errors are logged, not reported.
		#[secret]
		sentry_dsn: Option<String>,
		/// Where browsers reach the panel, e.g. `https://sa.evinvest.ltd`. The sign-in's
		/// redirect_uri is `<this>/auth/callback`, registered at concierge byte for byte; an
		/// `https` origin makes the cookies `__Host-` and `Secure`.
		#[required_in("production")]
		panel_public_origin: Option<String>,
		/// Where browsers reach concierge's `/api/auth/authorize`, e.g. `https://evinvest.ltd`.
		#[required_in("production")]
		concierge_public_origin: Option<String>,
		/// concierge's gRPC, from inside the cluster, e.g. `http://concierge:55670`.
		#[required_in("production")]
		concierge_grpc_addr: Option<String>,
		/// The panel's client secret at concierge (client id `sa`); concierge holds its hash.
		#[secret]
		#[required_in("production")]
		rp_client_secret_sa: Option<String>,
		/// Unix seconds of the commit the binary was built from (the image sets it): the
		/// version of the `sa` catalog `serve` publishes to concierge. Needed with the sign-in.
		panel_build_epoch: Option<u64>,
		/// The conductor's Ed25519 key for the assertions it signs to the services behind it,
		/// `<kid>:<base64 seed>` (`sa_auth`). With the three URLs below, or none of them.
		#[secret]
		#[required_in("production")]
		panel_assertion_key: Option<String>,
		/// review_archive, from inside the cluster, e.g. `http://review-archive:59110`.
		#[required_in("production")]
		panel_review_archive_url: Option<String>,
		/// playbook, from inside the cluster, e.g. `http://playbook-web.personal:59082`.
		#[required_in("production")]
		panel_playbook_url: Option<String>,
		/// sites_panel, from inside the cluster, e.g. `http://sites-panel:59121`: ingest, `/api/sites`,
		/// and the hubs' feeds.
		#[required_in("production")]
		panel_sites_url: Option<String>,
		/// Placement's work dir: its public archives and every study built over them, for the home
		/// map's overlay. Unset: placement is not connected.
		panel_placement_dir: Option<String>,
		/// The conductor's bot (`@evinvest_sa_bot`; not `telegram_token_main`). Unset: no Telegram
		/// notifications, and `serve` says so. Needs the forward configured too: sites' notes
		/// are what it sends.
		#[secret]
		telegram_bot_token: Option<String>,
		/// The bot's username, for the `t.me/<bot>` links. Unset: asked of `getMe` at start.
		telegram_bot_username: Option<String>,
		/// The language of the bot's messages: `ru` or `en`.
		telegram_locale: String = "ru",
		/// The relay alerts are mailed through, e.g. `smtp.gmail.com`: 465 is TLS, 587 STARTTLS, any other
		/// in the clear and only to loopback. Alerts go by mail once SMTP_PASSWORD is set; it needs all four.
		smtp_host: Option<String>,
		smtp_port: u16 = "587",
		smtp_username: Option<String>,
		#[secret]
		smtp_password: Option<String>,
		/// Whom alerts' mail is from: `Service-Arb <alerts@…>`.
		mail_from: Option<String>,
		/// House credits added per day, in millionths of a dollar, while under CREDITS_CAP.
		credits_daily: i64 = "15000",
		/// Where renewal stops; credits added or granted above it stay.
		credits_cap: i64 = "500000",
		/// A person's first credits, in CREDITS_CAPs (e.g. `1`). Needed by every command but
		/// `migrate`: there are no first credits by default.
		#[required_in("production")]
		credits_start_cap_multiple: Option<f64>,
		/// banking's ScopeLedger listener, from inside the cluster, e.g. `https://banking-scope-ledger:50054`: a
		/// person's wallet past their credits. With the five below, or none of them; unset, credits alone are spent.
		#[required_in("production")]
		scope_ledger_addr: Option<String>,
		/// Paths, not secrets: the CA banking's server certificate chains to, and the client certificate and key,
		/// mounted from the cluster's Secret.
		#[required_in("production")]
		scope_ledger_tls_ca_pem_file: Option<String>,
		#[required_in("production")]
		scope_ledger_tls_cert_pem_file: Option<String>,
		#[required_in("production")]
		scope_ledger_tls_key_pem_file: Option<String>,
		/// The caps SA asks a person's mandate for, in dollars (e.g. `100`): the most one charge takes, and
		/// the most charges take in 24 h.
		#[required_in("production")]
		mandate_cap_per_op: Option<String>,
		#[required_in("production")]
		mandate_cap_24h: Option<String>,
		/// The panel's Claude subscription (`claude setup-token`): the assistant's answers for whoever
		/// connected none of their own. Unset: only theirs.
		#[secret]
		claude_code_oauth_token: Option<String>,
		/// Where the Claude API is.
		anthropic_base_url: String = "https://api.anthropic.com",
		/// The panel's OpenAI key, asked when its Claude does not answer. Unset: never.
		#[secret]
		panel_openai_key: Option<String>,
		/// Where the OpenAI API is.
		panel_openai_base_url: String = "https://api.openai.com",
		/// Where a person's Claude sign-in code is exchanged for its token.
		claude_oauth_base: String = "https://platform.claude.com",
		/// Custody (docs/ARCHITECTURE.md, Custody), what a person's own models open through: Cloud Run's
		/// `https://custody-….run.app`, or in development a loopback `http://127.0.0.1:<port>`, which asks no one who
		/// calls. Unset outside production: nobody's own models connect or open. The image sets it, and the three below.
		#[required_in("production")]
		panel_custody_url: Option<String>,
		/// The pod's projected service-account token, whose audience is the provider below (a path, not a secret).
		#[required_in("production")]
		panel_custody_token_file: Option<String>,
		/// The workload identity provider that token is exchanged through:
		/// `projects/<number>/locations/global/workloadIdentityPools/<pool>/providers/<provider>`.
		#[required_in("production")]
		panel_custody_provider: Option<String>,
		/// The service account custody's one invoker is, whose ID token the conductor calls with.
		#[required_in("production")]
		panel_custody_caller: Option<String>,
		/// GoLogin's API token (app.gologin.com → Settings → API; a paid plan): its browsers'
		/// profiles; needs PANEL_BROWSERS_URL. Multilogin is each person's own.
		#[secret]
		gologin_token: Option<String>,
		/// What answers a Maps pack rank scan: `dataforseo` (its account below) or `browser` (MAPS_PACK_*);
		/// unset, the Maps pack is not offered, and the launcher says so.
		maps_pack: Option<String>,
		/// DataForSEO's API login (app.dataforseo.com → API Access): a Via a study's pull and a scan may name,
		/// the Maps pack's when MAPS_PACK names it, and keyword ideas and volumes; with DATAFORSEO_PASSWORD and
		/// DATAFORSEO_ORIGIN, or none of them.
		dataforseo_login: Option<String>,
		#[secret]
		dataforseo_password: Option<String>,
		/// `https://api.dataforseo.com`, or `https://sandbox.dataforseo.com`: made-up places, nothing billed.
		dataforseo_origin: Option<String>,
		/// The browser that reads Maps itself, when MAPS_PACK is `browser`: a `chrome-headless-shell` the
		/// patchright driver drives (PLAYWRIGHT_CLI_JS, PLAYWRIGHT_NODE_EXE); with MAPS_PACK_PROFILE and
		/// MAPS_PACK_PROXY, or none of them. Never one of the GBPs' browsers.
		maps_pack_chromium: Option<String>,
		/// Its profiles' directory, no one else's.
		maps_pack_profile: Option<String>,
		/// Where it reads Maps from: `direct` (this host's address), or a proxy's URL, credentials in it.
		#[secret]
		maps_pack_proxy: Option<String>,
		/// sa_browsers' runner, from inside the cluster, e.g. `http://browsers:59130`. Needs
		/// PANEL_ASSERTION_KEY: it trusts the conductor's assertion alone.
		panel_browsers_url: Option<String>,
		/// Grafana's server (the image's `grafanaServer` wrapper): `serve` runs it, at `/grafana/`.
		/// With PANEL_GRAFANA_DIR, or neither; needs the forward and a public origin.
		panel_grafana_server: Option<String>,
		/// Grafana's directory, e.g. `/data/grafana`: its socket, its data, its provisioning and
		/// the services' dashboards.
		panel_grafana_dir: Option<String>,
		/// The front end's static export (`frontend/` built, its `out/`), served on the same
		/// origin behind the API's routes; the image sets it. Unset: `serve` answers the API
		/// alone, and says so.
		panel_web_dir: Option<String>,
		/// Development only: an alias (`sa:operator`, `sa:admin`), a comma-separated list of
		/// `sa` permissions, or `none`. Signs whoever opens `/auth/login` in as a made-up user
		/// holding those, without concierge. Refused at start in any profile but
		/// `development`, beside any concierge variable, and unless PANEL_PUBLIC_ORIGIN is
		/// `http://localhost[:port]` or `http://127.0.0.1[:port]`.
		panel_dev_sign_in: Option<String>,
		/// The dev user's email, whichever permissions `PANEL_DEV_SIGN_IN` gives them.
		panel_dev_sign_in_email: Option<String>,
		/// A profile replica's link (`panel replica link`): this conductor is that account's replica, its writes
		/// pushed to the link's upstream, every sign-in in that account (docs/ARCHITECTURE.md, Profile replica).
		panel_upstream: Option<String>,
		app_env: String = "development",
	}
}

impl Settings {
	pub fn db_path(&self) -> eyre::Result<&Path> {
		let path = self.panel_db_path.as_deref().map(str::trim).filter(|p| !p.is_empty());
		Ok(Path::new(path.ok_or_else(|| eyre::eyre!("PANEL_DB_PATH must be set"))?))
	}

	pub fn history_db_path(&self) -> eyre::Result<&Path> {
		let path = self.panel_history_db_path.as_deref().map(str::trim).filter(|p| !p.is_empty());
		Ok(Path::new(path.ok_or_else(|| eyre::eyre!("PANEL_HISTORY_DB_PATH must be set"))?))
	}

	pub fn data_key(&self) -> eyre::Result<DataKey> {
		let hex = self.panel_data_key.as_deref().ok_or_else(|| eyre::eyre!("PANEL_DATA_KEY must be set"))?;
		Ok(DataKey::from_hex(hex)?)
	}

	pub fn renewal(&self) -> eyre::Result<Renewal> {
		let multiple = self.credits_start_cap_multiple.ok_or_else(|| eyre::eyre!("CREDITS_START_CAP_MULTIPLE must be set"))?;
		Ok(Renewal {
			daily: self.credits_daily,
			cap: self.credits_cap,
			start_cap_multiple: multiple,
		}
		.validate()?)
	}

	/// banking's ScopeLedger: `None` when none of its variables is set, some but not all a mistake, named. The PEM
	/// files are read here: one missing fails the boot, not the first charge.
	pub fn banking(&self) -> eyre::Result<Option<sa_server::banking::BankingConfig>> {
		let set = |v: &Option<String>| v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned);
		let vars = [
			("SCOPE_LEDGER_ADDR", set(&self.scope_ledger_addr)),
			("SCOPE_LEDGER_TLS_CA_PEM_FILE", set(&self.scope_ledger_tls_ca_pem_file)),
			("SCOPE_LEDGER_TLS_CERT_PEM_FILE", set(&self.scope_ledger_tls_cert_pem_file)),
			("SCOPE_LEDGER_TLS_KEY_PEM_FILE", set(&self.scope_ledger_tls_key_pem_file)),
			("MANDATE_CAP_PER_OP", set(&self.mandate_cap_per_op)),
			("MANDATE_CAP_24H", set(&self.mandate_cap_24h)),
		];
		let missing: Vec<&str> = vars.iter().filter(|(_, v)| v.is_none()).map(|(name, _)| *name).collect();
		if missing.len() == vars.len() {
			return Ok(None);
		}
		eyre::ensure!(missing.is_empty(), "banking needs {} too", missing.join(", "));
		let [addr, ca, cert, key, cap_per_op, cap_24h] = vars.map(|(_, v)| v.expect("none missing"));
		// never plain: the service token rides every call
		let url = url::Url::parse(&addr).map_err(|e| eyre::eyre!("SCOPE_LEDGER_ADDR is not a URL: {e}"))?;
		eyre::ensure!(
			url.scheme() == "https" && url.host_str().is_some_and(|h| !h.is_empty()) && url.path() == "/" && url.query().is_none(),
			"SCOPE_LEDGER_ADDR must be a bare https:// address, not {addr}"
		);
		let pem = |var: &str, path: &str| -> eyre::Result<String> {
			let text = std::fs::read_to_string(path).map_err(|e| eyre::eyre!("{var}: {path}: {e}"))?;
			eyre::ensure!(text.contains("-----BEGIN "), "{var}: {path} holds no PEM");
			Ok(text)
		};
		Ok(Some(sa_server::banking::BankingConfig {
			ca_pem: pem("SCOPE_LEDGER_TLS_CA_PEM_FILE", &ca)?,
			client_cert_pem: pem("SCOPE_LEDGER_TLS_CERT_PEM_FILE", &cert)?,
			client_key_pem: zeroize::Zeroizing::new(pem("SCOPE_LEDGER_TLS_KEY_PEM_FILE", &key)?),
			addr,
			cap_per_op,
			cap_24h,
		}))
	}

	/// The assistant's models.
	/// Custody, and who the conductor is to it; `None` unset, outside production.
	pub fn custody(&self) -> eyre::Result<Option<sa_panel::custody::Custody>> {
		use sa_panel::custody::{Custody, Identity};
		let Some(url) = self.panel_custody_url.clone() else { return Ok(None) };
		let identity = match (&self.panel_custody_token_file, &self.panel_custody_provider, &self.panel_custody_caller) {
			(Some(file), Some(provider), Some(caller)) => Some(Identity::new(file.into(), provider.clone(), caller.clone())),
			(None, None, None) => None,
			_ => eyre::bail!("PANEL_CUSTODY_TOKEN_FILE, PANEL_CUSTODY_PROVIDER and PANEL_CUSTODY_CALLER: all three or none"),
		};
		if identity.is_none() {
			let parsed = url::Url::parse(&url).map_err(|e| eyre::eyre!("PANEL_CUSTODY_URL is not a URL: {e}"))?;
			let loopback = parsed.host_str().is_some_and(|h| matches!(h, "localhost" | "127.0.0.1" | "[::1]"));
			eyre::ensure!(
				self.app_env != "production" && parsed.scheme() == "http" && loopback,
				"PANEL_CUSTODY_URL with no identity is development's loopback custody alone"
			);
		}
		Ok(Some(Custody::new(url, identity)))
	}

	pub fn model(&self) -> sa_server::model::Model {
		let ours = [(Provider::Claude, &self.claude_code_oauth_token), (Provider::OpenAi, &self.panel_openai_key)]
			.into_iter()
			.filter_map(|(provider, secret)| {
				let secret = secret.as_deref().map(str::trim).filter(|s| !s.is_empty())?;
				Some((provider, zeroize::Zeroizing::new(secret.to_owned())))
			})
			.collect();
		sa_server::model::Model::new(
			sa_server::model::Origins {
				claude: self.anthropic_base_url.clone(),
				claude_sign_in: self.claude_oauth_base.clone(),
				openai: self.panel_openai_base_url.clone(),
			},
			ours,
		)
	}

	/// The front end's files, when `PANEL_WEB_DIR` names them.
	pub fn web(&self) -> eyre::Result<Option<sa_server::web::Files>> {
		let Some(dir) = self.panel_web_dir.as_deref().map(str::trim).filter(|d| !d.is_empty()) else {
			return Ok(None);
		};
		Ok(Some(sa_server::web::Files::try_new(Path::new(dir))?))
	}

	/// `None` without `TELEGRAM_BOT_TOKEN`: the bot is off.
	pub fn telegram(&self) -> eyre::Result<Option<TelegramSettings>> {
		let Some(token) = self.telegram_bot_token.as_deref().map(str::trim).filter(|t| !t.is_empty()) else {
			return Ok(None);
		};
		Ok(Some(TelegramSettings {
			token: token.to_owned(),
			username: self.telegram_bot_username.as_deref().map(str::trim).filter(|u| !u.is_empty()).map(str::to_owned),
			locale: self
				.telegram_locale
				.trim()
				.parse()
				.wrap_err_with(|| format!("TELEGRAM_LOCALE {:?} is not one of en, ru", self.telegram_locale))?,
		}))
	}

	/// The mail relay: `None` without `SMTP_PASSWORD`, which turns it on; it then needs the rest.
	pub fn smtp(&self) -> eyre::Result<Option<Smtp>> {
		let set = |v: &Option<String>| v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned);
		let Some(password) = set(&self.smtp_password) else {
			return Ok(None);
		};
		let need = |name: &str, v: &Option<String>| set(v).ok_or_else(|| eyre::eyre!("SMTP_PASSWORD needs {name} too"));
		Ok(Some(Smtp {
			host: need("SMTP_HOST", &self.smtp_host)?,
			port: self.smtp_port,
			username: need("SMTP_USERNAME", &self.smtp_username)?,
			password: zeroize::Zeroizing::new(password),
			from: need("MAIL_FROM", &self.mail_from)?,
		}))
	}

	/// `None` when none of the sign-in variables is set: `serve` then answers ingest alone.
	/// Some but not all is a mistake, named.
	pub fn sign_in(&self) -> eyre::Result<Option<SignInSettings>> {
		let vars = [
			("PANEL_PUBLIC_ORIGIN", &self.panel_public_origin),
			("CONCIERGE_PUBLIC_ORIGIN", &self.concierge_public_origin),
			("CONCIERGE_GRPC_ADDR", &self.concierge_grpc_addr),
			("RP_CLIENT_SECRET_SA", &self.rp_client_secret_sa),
		];
		let set = |v: &Option<String>| v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned);
		let missing: Vec<&str> = vars.iter().filter(|(_, v)| set(v).is_none()).map(|(name, _)| *name).collect();
		if missing.len() == vars.len() {
			return Ok(None);
		}
		eyre::ensure!(missing.is_empty(), "signing in needs {} too", missing.join(", "));
		let build_epoch = self
			.panel_build_epoch
			.ok_or_else(|| eyre::eyre!("signing in needs PANEL_BUILD_EPOCH too: the unix seconds of the build's commit, the version of the catalog published to concierge"))?;
		let get = |v: &Option<String>| set(v).unwrap_or_default();
		if self.app_env == "production" {
			bare_https_origin(Var {
				name: "PANEL_PUBLIC_ORIGIN",
				raw: &get(&self.panel_public_origin),
			})?;
			bare_https_origin(Var {
				name: "CONCIERGE_PUBLIC_ORIGIN",
				raw: &get(&self.concierge_public_origin),
			})?;
		}
		Ok(Some(SignInSettings {
			panel_origin: get(&self.panel_public_origin),
			concierge_origin: get(&self.concierge_public_origin),
			concierge_grpc: get(&self.concierge_grpc_addr),
			client_secret: get(&self.rp_client_secret_sa),
			build_epoch,
		}))
	}

	/// The services behind the conductor (docs/ARCHITECTURE.md, Forward): `None` when none of their
	/// variables is set; some but not all is a mistake, named.
	pub fn forward(&self) -> eyre::Result<Option<sa_server::forward::Upstreams>> {
		let [sites, review_archive, playbook] = CONSUMED;
		let vars = [
			("PANEL_ASSERTION_KEY", &self.panel_assertion_key),
			(review_archive, &self.panel_review_archive_url),
			(playbook, &self.panel_playbook_url),
			(sites, &self.panel_sites_url),
		];
		let missing: Vec<&str> = vars.iter().filter(|(_, v)| v.as_deref().is_none_or(|v| v.trim().is_empty())).map(|(name, _)| *name).collect();
		if missing.len() == vars.len() {
			return Ok(None);
		}
		eyre::ensure!(missing.is_empty(), "the forward needs {} too", missing.join(", "));
		let uri = |name: &str, v: &Option<String>| {
			bare_http_origin(Var {
				name,
				raw: v.as_deref().expect("checked above"),
			})
		};
		Ok(Some(sa_server::forward::Upstreams {
			review_archive: uri(review_archive, &self.panel_review_archive_url)?,
			playbook: uri(playbook, &self.panel_playbook_url)?,
			sites: uri(sites, &self.panel_sites_url)?,
			signer: self
				.panel_assertion_key
				.as_deref()
				.expect("checked above")
				.trim()
				.parse()
				.map_err(|e| eyre::eyre!("PANEL_ASSERTION_KEY: {e}"))?,
		}))
	}

	/// Placement over its work dir: `None` when PANEL_PLACEMENT_DIR is unset.
	pub fn placement(&self) -> eyre::Result<Option<sa_server::placement::Placement>> {
		let Some(dir) = self.panel_placement_dir.as_deref().map(str::trim).filter(|v| !v.is_empty()) else {
			return Ok(None);
		};
		let (listings, packs, keywords, answers) = self.sources()?;
		Ok(Some(sa_server::placement::Placement::new(dir.into(), listings, packs, keywords, answers)))
	}

	/// Who answers a listing or a place (Google Places, on the keys a buy picks; DataForSEO with its account),
	/// the Maps pack (none without MAPS_PACK), keyword data and AI answers (none without DataForSEO's account); a
	/// source half set, or MAPS_PACK naming one that is not, is a mistake, named.
	#[expect(clippy::type_complexity, reason = "each is placement's, handed to it at once")]
	fn sources(
		&self,
	) -> eyre::Result<(
		gmaps_scan_listing::Listings,
		Option<gmaps_scan_pack::Packs>,
		Option<gmaps_scan_keywords::Keywords>,
		Option<gmaps_scan_ai::Answers>,
	)> {
		let set = |v: &Option<String>| v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned);
		let all_or_none = |vars: [(&str, Option<String>); 3]| -> eyre::Result<Option<[String; 3]>> {
			match vars.iter().filter(|(_, v)| v.is_some()).count() {
				0 => Ok(None),
				3 => Ok(Some(vars.map(|(_, v)| v.expect("counted")))),
				_ => eyre::bail!(
					"{} go together; unset: {}",
					vars.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", "),
					vars.iter().filter(|(_, v)| v.is_none()).map(|(n, _)| *n).collect::<Vec<_>>().join(", ")
				),
			}
		};
		let dataforseo = all_or_none([
			("DATAFORSEO_LOGIN", set(&self.dataforseo_login)),
			("DATAFORSEO_PASSWORD", set(&self.dataforseo_password)),
			("DATAFORSEO_ORIGIN", set(&self.dataforseo_origin)),
		])?
		.map(|[login, password, origin]| -> eyre::Result<gmaps_scan_dataforseo::DataForSeo> {
			if self.app_env == "production" {
				bare_https_origin(Var {
					name: "DATAFORSEO_ORIGIN",
					raw: &origin,
				})?;
			}
			Ok(gmaps_scan_dataforseo::DataForSeo { login, password, origin })
		})
		.transpose()?;
		let browser = all_or_none([
			("MAPS_PACK_CHROMIUM", set(&self.maps_pack_chromium)),
			("MAPS_PACK_PROFILE", set(&self.maps_pack_profile)),
			("MAPS_PACK_PROXY", set(&self.maps_pack_proxy)),
		])?
		.map(|[chromium, profile, proxy]| gmaps_scan_pack::Browser {
			chromium: chromium.into(),
			profile: profile.into(),
			proxy: match proxy.as_str() {
				"direct" => gmaps_scan_pack::Proxy::Direct,
				_ => gmaps_scan_pack::Proxy::Via(proxy),
			},
		});
		let packs = match set(&self.maps_pack).as_deref() {
			None => None,
			Some("dataforseo") => Some(gmaps_scan_pack::Config::DataForSeo(
				dataforseo
					.clone()
					.ok_or_else(|| eyre::eyre!("MAPS_PACK is dataforseo, and DATAFORSEO_LOGIN, DATAFORSEO_PASSWORD and DATAFORSEO_ORIGIN are unset"))?,
			)),
			Some("browser") =>
				Some(gmaps_scan_pack::Config::Browser(browser.ok_or_else(|| {
					eyre::eyre!("MAPS_PACK is browser, and MAPS_PACK_CHROMIUM, MAPS_PACK_PROFILE and MAPS_PACK_PROXY are unset")
				})?)),
			Some(other) => eyre::bail!("MAPS_PACK is {other:?}: dataforseo or browser"),
		}
		.map(gmaps_scan_pack::Packs::try_from)
		.transpose()
		.wrap_err("what answers the Maps pack")?;
		let listings = gmaps_scan_listing::Listings::try_from(gmaps_scan_listing::Config {
			places: Some(gmaps_scan_listing::Places {
				origin: sa_places::ORIGIN.to_owned(),
			}),
			dataforseo: dataforseo.clone(),
		})
		.wrap_err("who answers a listing")?;
		let keywords = dataforseo
			.clone()
			.map(|a| gmaps_scan_keywords::Keywords::try_from(gmaps_scan_keywords::Config::DataForSeo(a)))
			.transpose()
			.wrap_err("what answers keyword data")?;
		let answers = dataforseo
			.map(|a| gmaps_scan_ai::Answers::try_from(gmaps_scan_ai::Config::DataForSeo(a)))
			.transpose()
			.wrap_err("what answers AI answers")?;
		Ok((listings, packs, keywords, answers))
	}

	/// The gmails' browsers: `None` without the runner; GOLOGIN_TOKEN without it is a mistake, named.
	/// GoLogin without its token answers 503.
	pub fn browsers(&self) -> eyre::Result<Option<sa_server::browser::Connected>> {
		let set = |v: &Option<String>| v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned);
		let gologin = set(&self.gologin_token);
		let url = match (gologin.is_some(), set(&self.panel_browsers_url)) {
			(false, None) => return Ok(None),
			(_, Some(u)) => u,
			(true, None) => eyre::bail!("GOLOGIN_TOKEN needs PANEL_BROWSERS_URL too"),
		};
		let signer = set(&self.panel_assertion_key)
			.ok_or_else(|| eyre::eyre!("PANEL_BROWSERS_URL needs PANEL_ASSERTION_KEY: the runner trusts the conductor's assertion alone"))?
			.parse()
			.map_err(|e| eyre::eyre!("PANEL_ASSERTION_KEY: {e}"))?;
		let url = bare_http_origin(Var {
			name: "PANEL_BROWSERS_URL",
			raw: &url,
		})?
		.to_string();
		let browsers = sa_panel::browsers::Browsers::try_new(gologin.map(zeroize::Zeroizing::new))?;
		Ok(Some(sa_server::browser::Connected::try_new(browsers, &url, signer)?))
	}

	/// `None` when neither variable is set; one without the other is a mistake, named.
	pub fn grafana(&self) -> eyre::Result<Option<GrafanaSettings>> {
		let set = |v: &Option<String>| v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(PathBuf::from);
		match (set(&self.panel_grafana_server), set(&self.panel_grafana_dir)) {
			(None, None) => Ok(None),
			(Some(server), Some(dir)) => Ok(Some(GrafanaSettings { server, dir })),
			(Some(_), None) => eyre::bail!("PANEL_GRAFANA_SERVER needs PANEL_GRAFANA_DIR too"),
			(None, Some(_)) => eyre::bail!("PANEL_GRAFANA_DIR needs PANEL_GRAFANA_SERVER too"),
		}
	}

	/// `None` without `PANEL_DEV_SIGN_IN`. With it, refused unless this is development on the
	/// developer's own machine — the way concierge refuses `RP_DEV_REDIRECT_URIS`: anyone who
	/// reaches `/auth/login` is let in, so it must never be reachable from anywhere else.
	pub fn dev_sign_in(&self) -> eyre::Result<Option<DevSignIn>> {
		let set = |v: &Option<String>| v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned);
		let Some(who) = set(&self.panel_dev_sign_in) else {
			return Ok(None);
		};
		eyre::ensure!(
			self.app_env == ev_lib::settings::DEFAULT_PROFILE,
			"PANEL_DEV_SIGN_IN must never be set outside development (APP_ENV={}): it signs anyone in without concierge",
			self.app_env
		);
		let concierge: Vec<&str> = [
			("CONCIERGE_PUBLIC_ORIGIN", &self.concierge_public_origin),
			("CONCIERGE_GRPC_ADDR", &self.concierge_grpc_addr),
			("RP_CLIENT_SECRET_SA", &self.rp_client_secret_sa),
		]
		.into_iter()
		.filter(|(_, v)| set(v).is_some())
		.map(|(name, _)| name)
		.collect();
		eyre::ensure!(concierge.is_empty(), "PANEL_DEV_SIGN_IN replaces the concierge sign-in: unset {}", concierge.join(", "));
		let permissions = dev_permissions(&who)?;
		let origin = set(&self.panel_public_origin).ok_or_else(|| eyre::eyre!("PANEL_DEV_SIGN_IN needs PANEL_PUBLIC_ORIGIN, e.g. http://$PANEL_BIND"))?;
		loopback_http_origin(&origin)?;
		let email = set(&self.panel_dev_sign_in_email).ok_or_else(|| eyre::eyre!("PANEL_DEV_SIGN_IN needs PANEL_DEV_SIGN_IN_EMAIL: whom it signs in as, whatever the permissions"))?;
		Ok(Some(DevSignIn {
			permissions,
			email,
			panel_origin: origin,
		}))
	}
}

/// The Telegram bot, when it is configured.
pub struct TelegramSettings {
	pub token: String,
	pub username: Option<String>,
	pub locale: Locale,
}

impl std::fmt::Debug for TelegramSettings {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.debug_struct("TelegramSettings")
			.field("username", &self.username)
			.field("locale", &self.locale)
			.finish_non_exhaustive()
	}
}

/// What signing in needs, all of it or none.
pub struct SignInSettings {
	pub panel_origin: String,
	pub concierge_origin: String,
	pub concierge_grpc: String,
	pub client_secret: String,
	/// The version of the catalog published at boot.
	pub build_epoch: u64,
}

impl std::fmt::Debug for SignInSettings {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.debug_struct("SignInSettings")
			.field("panel_origin", &self.panel_origin)
			.field("concierge_origin", &self.concierge_origin)
			.field("concierge_grpc", &self.concierge_grpc)
			.field("build_epoch", &self.build_epoch)
			.finish_non_exhaustive()
	}
}

/// Grafana, when it is configured.
pub struct GrafanaSettings {
	pub server: PathBuf,
	pub dir: PathBuf,
}

/// `PANEL_DEV_SIGN_IN`, checked: who everyone signs in as, and where.
#[derive(Debug)]
pub struct DevSignIn {
	pub permissions: PermissionSet,
	pub email: String,
	pub panel_origin: String,
}

/// `--print-required-vars[=PROFILE]` (default `production`): the variables a deploy into
/// that profile must provide, one per line, for the gitops preflight. Read before clap,
/// which would otherwise demand a subcommand.
pub fn print_required_vars_for() -> Option<String> {
	const FLAG: &str = "--print-required-vars";
	let mut args = std::env::args().skip(1);
	let arg = args.next()?;
	match arg.split_once('=') {
		Some((FLAG, profile)) => Some(profile.to_owned()),
		Some(_) => None,
		None if arg == FLAG => Some(args.next().unwrap_or_else(|| "production".to_owned())),
		None => None,
	}
}

/// A variable's name, and its value as set.
struct Var<'a> {
	name: &'a str,
	raw: &'a str,
}

/// An in-cluster peer's address: `http://host[:port]`, nothing after it.
fn bare_http_origin(Var { name, raw }: Var<'_>) -> eyre::Result<axum::http::Uri> {
	let raw = raw.trim();
	let uri: axum::http::Uri = raw.parse().map_err(|e| eyre::eyre!("{name} is not a URL: {e}"))?;
	eyre::ensure!(
		uri.scheme_str() == Some("http") && uri.path() == "/" && uri.query().is_none(),
		"{name} must be a bare http:// origin, not {raw}"
	);
	Ok(uri)
}

/// `PANEL_DEV_SIGN_IN`'s set, resolved against the `sa` catalog.
fn dev_permissions(raw: &str) -> eyre::Result<PermissionSet> {
	if raw == "none" {
		return Ok(PermissionSet::from_iter(Vec::<String>::new()));
	}
	let catalog = Catalog::collect("sa", 0);
	let everyone = catalog.aliases.get("sa:everyone").expect("sa_auth declares it"); // concierge's: every member of the scope holds it
	if let Some(members) = catalog.aliases.get(raw) {
		return Ok(members.iter().chain(everyone).cloned().collect());
	}
	let listed: Vec<&str> = raw.split(',').map(str::trim).collect();
	if let Some(unknown) = listed.iter().find(|p| !catalog.permissions.contains(**p)) {
		let aliases: Vec<&str> = catalog.aliases.keys().map(String::as_str).collect();
		eyre::bail!("PANEL_DEV_SIGN_IN: `{unknown}` is neither `none`, an alias ({}), nor an sa permission", aliases.join(", "));
	}
	Ok(listed.into_iter().chain(everyone.iter().map(String::as_str)).collect())
}

/// `http://localhost[:port]` or `http://127.0.0.1[:port]`, nothing after it: an origin only
/// this machine's browser reaches.
fn loopback_http_origin(raw: &str) -> eyre::Result<()> {
	let refused = || eyre::eyre!("PANEL_DEV_SIGN_IN: PANEL_PUBLIC_ORIGIN must be http://localhost[:port] or http://127.0.0.1[:port], not {raw:?}");
	let url = url::Url::parse(raw).map_err(|_| refused())?;
	let loopback = matches!(url.host(), Some(url::Host::Domain("localhost") | url::Host::Ipv4(std::net::Ipv4Addr::LOCALHOST)));
	let bare = url.path() == "/" && url.query().is_none() && url.fragment().is_none() && url.username().is_empty() && url.password().is_none();
	eyre::ensure!(url.scheme() == "http" && loopback && bare, refused());
	Ok(())
}

/// In production an origin the browser is sent to or told about is `https://host[:port]`,
/// nothing after it: plain http would drop the `__Host-`/`Secure` cookies, and a path would
/// end up inside the redirect URI concierge compares byte for byte.
fn bare_https_origin(Var { name: var, raw }: Var<'_>) -> eyre::Result<()> {
	let url = url::Url::parse(raw).map_err(|e| eyre::eyre!("{var} is not a URL: {e}"))?;
	eyre::ensure!(url.scheme() == "https", "{var} must be https in production");
	eyre::ensure!(url.host_str().is_some_and(|h| !h.is_empty()), "{var} has no host");
	eyre::ensure!(
		url.path() == "/" && url.query().is_none() && url.fragment().is_none() && url.username().is_empty() && url.password().is_none(),
		"{var} must be an origin alone, e.g. https://sa.evinvest.ltd"
	);
	Ok(())
}

#[cfg(test)]
mod tests {
	use std::collections::HashMap;

	use super::*;

	/// The env surface is the deploy contract (the image env and the cluster Secret use these
	/// names); a rename here must be deliberate.
	/// What production's image sets of custody.
	const BANKING: [(&str, &str); 6] = [
		("SCOPE_LEDGER_ADDR", "https://banking-scope-ledger:50054"),
		("SCOPE_LEDGER_TLS_CA_PEM_FILE", "/etc/settings/SCOPE_LEDGER_TLS_CA_PEM"),
		("SCOPE_LEDGER_TLS_CERT_PEM_FILE", "/etc/settings/SCOPE_LEDGER_TLS_CERT_PEM"),
		("SCOPE_LEDGER_TLS_KEY_PEM_FILE", "/etc/settings/SCOPE_LEDGER_TLS_KEY_PEM"),
		("MANDATE_CAP_PER_OP", "100"),
		("MANDATE_CAP_24H", "300"),
	];

	const CUSTODY: [(&str, &str); 4] = [
		("PANEL_CUSTODY_URL", "https://custody-1.europe-west1.run.app"),
		("PANEL_CUSTODY_TOKEN_FILE", "/var/run/secrets/custody/token"),
		("PANEL_CUSTODY_PROVIDER", "projects/1/locations/global/workloadIdentityPools/cluster/providers/rpi5"),
		("PANEL_CUSTODY_CALLER", "sa-custody-caller@p.iam.gserviceaccount.com"),
	];

	#[test]
	fn env_surface_matches_the_deploy_contract() {
		assert_eq!(
			Settings::var_names(),
			[
				"PANEL_DB_PATH",
				"PANEL_HISTORY_DB_PATH",
				"PANEL_DATA_KEY",
				"SENTRY_DSN",
				"PANEL_PUBLIC_ORIGIN",
				"CONCIERGE_PUBLIC_ORIGIN",
				"CONCIERGE_GRPC_ADDR",
				"RP_CLIENT_SECRET_SA",
				"PANEL_BUILD_EPOCH",
				"PANEL_ASSERTION_KEY",
				"PANEL_REVIEW_ARCHIVE_URL",
				"PANEL_PLAYBOOK_URL",
				"PANEL_SITES_URL",
				"PANEL_PLACEMENT_DIR",
				"TELEGRAM_BOT_TOKEN",
				"TELEGRAM_BOT_USERNAME",
				"TELEGRAM_LOCALE",
				"SMTP_HOST",
				"SMTP_PORT",
				"SMTP_USERNAME",
				"SMTP_PASSWORD",
				"MAIL_FROM",
				"CREDITS_DAILY",
				"CREDITS_CAP",
				"CREDITS_START_CAP_MULTIPLE",
				"SCOPE_LEDGER_ADDR",
				"SCOPE_LEDGER_TLS_CA_PEM_FILE",
				"SCOPE_LEDGER_TLS_CERT_PEM_FILE",
				"SCOPE_LEDGER_TLS_KEY_PEM_FILE",
				"MANDATE_CAP_PER_OP",
				"MANDATE_CAP_24H",
				"CLAUDE_CODE_OAUTH_TOKEN",
				"ANTHROPIC_BASE_URL",
				"PANEL_OPENAI_KEY",
				"PANEL_OPENAI_BASE_URL",
				"CLAUDE_OAUTH_BASE",
				"PANEL_CUSTODY_URL",
				"PANEL_CUSTODY_TOKEN_FILE",
				"PANEL_CUSTODY_PROVIDER",
				"PANEL_CUSTODY_CALLER",
				"GOLOGIN_TOKEN",
				"MAPS_PACK",
				"DATAFORSEO_LOGIN",
				"DATAFORSEO_PASSWORD",
				"DATAFORSEO_ORIGIN",
				"MAPS_PACK_CHROMIUM",
				"MAPS_PACK_PROFILE",
				"MAPS_PACK_PROXY",
				"PANEL_BROWSERS_URL",
				"PANEL_GRAFANA_SERVER",
				"PANEL_GRAFANA_DIR",
				"PANEL_WEB_DIR",
				"PANEL_DEV_SIGN_IN",
				"PANEL_DEV_SIGN_IN_EMAIL",
				"PANEL_UPSTREAM",
				"APP_ENV"
			]
		);
		assert_eq!(
			Settings::required_var_names("production"),
			[
				"PANEL_DB_PATH",
				"PANEL_HISTORY_DB_PATH",
				"PANEL_DATA_KEY",
				"PANEL_PUBLIC_ORIGIN",
				"CONCIERGE_PUBLIC_ORIGIN",
				"CONCIERGE_GRPC_ADDR",
				"RP_CLIENT_SECRET_SA",
				"PANEL_ASSERTION_KEY",
				"PANEL_REVIEW_ARCHIVE_URL",
				"PANEL_PLAYBOOK_URL",
				"PANEL_SITES_URL",
				"CREDITS_START_CAP_MULTIPLE",
				"SCOPE_LEDGER_ADDR",
				"SCOPE_LEDGER_TLS_CA_PEM_FILE",
				"SCOPE_LEDGER_TLS_CERT_PEM_FILE",
				"SCOPE_LEDGER_TLS_KEY_PEM_FILE",
				"MANDATE_CAP_PER_OP",
				"MANDATE_CAP_24H",
				"PANEL_CUSTODY_URL",
				"PANEL_CUSTODY_TOKEN_FILE",
				"PANEL_CUSTODY_PROVIDER",
				"PANEL_CUSTODY_CALLER",
			]
		);
		assert!(Settings::required_var_names("development").is_empty());
	}

	fn from(vars: &[(&str, &str)]) -> Result<Settings, ev_lib::settings::SettingsError> {
		let map: HashMap<String, String> = vars.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
		Settings::from_source(|k| map.get(k).cloned())
	}

	#[test]
	fn secrets_are_lazy_and_never_print() {
		let s = from(&[]).unwrap();
		assert_eq!(format!("{:#}", s.data_key().unwrap_err()), "PANEL_DATA_KEY must be set");
		assert!(from(&[("PANEL_DATA_KEY", "short")]).unwrap().data_key().is_err());
		assert!(from(&[("APP_ENV", "production")]).is_err());
		let key = "ab".repeat(32);
		let s = from(&[("PANEL_DATA_KEY", &key), ("PANEL_DB_PATH", "/data/panel.db")]).unwrap();
		assert!(s.data_key().is_ok());
		assert_eq!(s.db_path().unwrap(), std::path::Path::new("/data/panel.db"));
		assert_eq!(format!("{}", from(&[]).unwrap().db_path().unwrap_err()), "PANEL_DB_PATH must be set");
		let shown = format!("{s:?}");
		assert!(!shown.contains(&key), "{shown}");
	}

	#[test]
	fn sign_in_is_all_or_nothing() {
		assert!(from(&[]).unwrap().sign_in().unwrap().is_none());
		let partial = from(&[("PANEL_PUBLIC_ORIGIN", "https://sa.evinvest.ltd")]).unwrap().sign_in().unwrap_err();
		assert_eq!(format!("{partial}"), "signing in needs CONCIERGE_PUBLIC_ORIGIN, CONCIERGE_GRPC_ADDR, RP_CLIENT_SECRET_SA too");
		let secret = "s".repeat(40);
		let full = from(&[
			("PANEL_PUBLIC_ORIGIN", "https://sa.evinvest.ltd"),
			("CONCIERGE_PUBLIC_ORIGIN", "https://evinvest.ltd"),
			("CONCIERGE_GRPC_ADDR", "http://concierge:55670"),
			("RP_CLIENT_SECRET_SA", &secret),
		])
		.unwrap();
		let e = format!("{}", full.sign_in().unwrap_err());
		assert!(e.contains("PANEL_BUILD_EPOCH"), "{e}");
		let full = from(&[
			("PANEL_PUBLIC_ORIGIN", "https://sa.evinvest.ltd"),
			("CONCIERGE_PUBLIC_ORIGIN", "https://evinvest.ltd"),
			("CONCIERGE_GRPC_ADDR", "http://concierge:55670"),
			("RP_CLIENT_SECRET_SA", &secret),
			("PANEL_BUILD_EPOCH", "1791100000"),
		])
		.unwrap();
		assert_eq!(full.sign_in().unwrap().unwrap().build_epoch, 1_791_100_000);
		assert_eq!(full.sign_in().unwrap().unwrap().concierge_grpc, "http://concierge:55670");
		assert!(!format!("{full:?}").contains(&secret), "the client secret never prints");
	}

	#[test]
	fn telegram_is_off_without_a_token() {
		assert!(from(&[]).unwrap().telegram().unwrap().is_none());
		let token = "123456:secret-bot-token";
		let on = from(&[("TELEGRAM_BOT_TOKEN", token), ("TELEGRAM_BOT_USERNAME", "evinvest_sa_bot")]).unwrap();
		let tg = on.telegram().unwrap().unwrap();
		assert_eq!((tg.username.as_deref(), tg.locale), (Some("evinvest_sa_bot"), Locale::Ru));
		assert!(!format!("{on:?} {tg:?}").contains(token), "the token never prints");
		assert_eq!(
			from(&[("TELEGRAM_BOT_TOKEN", token), ("TELEGRAM_LOCALE", "en")]).unwrap().telegram().unwrap().unwrap().locale,
			Locale::En
		);
		assert!(from(&[("TELEGRAM_BOT_TOKEN", token), ("TELEGRAM_LOCALE", "de")]).unwrap().telegram().is_err());
	}

	#[test]
	fn production_origins_are_bare_https() {
		let key = "0".repeat(64);
		let secret = "s".repeat(40);
		let with = |panel: &str, concierge: &str| {
			from(&[
				("APP_ENV", "production"),
				("PANEL_DB_PATH", "/data/panel.db"),
				("PANEL_HISTORY_DB_PATH", "/data/queries_history.db"),
				("PANEL_DATA_KEY", &key),
				("PANEL_PUBLIC_ORIGIN", panel),
				("CONCIERGE_PUBLIC_ORIGIN", concierge),
				("CONCIERGE_GRPC_ADDR", "http://concierge:55670"),
				("RP_CLIENT_SECRET_SA", &secret),
				("PANEL_BUILD_EPOCH", "1791100000"),
				("PANEL_ASSERTION_KEY", "k1:AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8="),
				("PANEL_REVIEW_ARCHIVE_URL", "http://review-archive:59110"),
				("PANEL_PLAYBOOK_URL", "http://playbook-web.personal:59082"),
				("PANEL_SITES_URL", "http://sites-panel:59121"),
				("CREDITS_START_CAP_MULTIPLE", "1"),
				BANKING[0],
				BANKING[1],
				BANKING[2],
				BANKING[3],
				BANKING[4],
				BANKING[5],
				CUSTODY[0],
				CUSTODY[1],
				CUSTODY[2],
				CUSTODY[3],
			])
			.unwrap()
			.sign_in()
		};
		assert!(with("https://sa.evinvest.ltd", "https://evinvest.ltd/").is_ok());
		for (panel, why) in [
			("http://sa.evinvest.ltd", "must be https"),
			("https://sa.evinvest.ltd/panel", "an origin alone"),
			("https://sa.evinvest.ltd/?a=1", "an origin alone"),
			("https://sa.evinvest.ltd/#x", "an origin alone"),
			("https://u:p@sa.evinvest.ltd", "an origin alone"),
			("sa.evinvest.ltd", "not a URL"),
		] {
			let e = format!("{}", with(panel, "https://evinvest.ltd").unwrap_err());
			assert!(e.contains("PANEL_PUBLIC_ORIGIN"), "{panel}: {e}");
			assert!(e.contains(why), "{panel}: {e}");
		}
		let e = format!("{}", with("https://sa.evinvest.ltd", "http://evinvest.ltd").unwrap_err());
		assert!(e.contains("CONCIERGE_PUBLIC_ORIGIN"), "{e}");
		assert!(
			from(&[
				("PANEL_PUBLIC_ORIGIN", "http://localhost:59120"),
				("CONCIERGE_PUBLIC_ORIGIN", "http://localhost:3000"),
				("CONCIERGE_GRPC_ADDR", "http://localhost:55670"),
				("RP_CLIENT_SECRET_SA", &secret),
				("PANEL_BUILD_EPOCH", "1791100000"),
				("PANEL_ASSERTION_KEY", "k1:AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8="),
				("PANEL_REVIEW_ARCHIVE_URL", "http://review-archive:59110"),
				("PANEL_PLAYBOOK_URL", "http://playbook-web.personal:59082"),
				("PANEL_SITES_URL", "http://sites-panel:59121"),
			])
			.unwrap()
			.sign_in()
			.is_ok(),
			"plain http is for development"
		);
	}

	#[test]
	fn dev_sign_in_is_development_on_loopback_only() {
		assert!(from(&[]).unwrap().dev_sign_in().unwrap().is_none());
		let dev = |vars: &[(&str, &str)]| {
			let mut vars = vars.to_vec();
			if !vars.iter().any(|(k, _)| *k == "PANEL_DEV_SIGN_IN_EMAIL") {
				vars.push(("PANEL_DEV_SIGN_IN_EMAIL", "dev@localhost"));
			}
			from(&vars).unwrap().dev_sign_in()
		};
		let on = dev(&[("PANEL_DEV_SIGN_IN", "sa:admin"), ("PANEL_PUBLIC_ORIGIN", "http://127.0.0.1:59120")]).unwrap().unwrap();
		assert_eq!(on.email, "dev@localhost");
		let e = format!(
			"{}",
			from(&[("PANEL_DEV_SIGN_IN", "sa:admin"), ("PANEL_PUBLIC_ORIGIN", "http://localhost")])
				.unwrap()
				.dev_sign_in()
				.unwrap_err()
		);
		assert!(e.contains("needs PANEL_DEV_SIGN_IN_EMAIL"), "no email of its own per permission set: {e}");
		let op = dev(&[
			("PANEL_DEV_SIGN_IN", "sa:operator"),
			("PANEL_DEV_SIGN_IN_EMAIL", "ann@example.com"),
			("PANEL_PUBLIC_ORIGIN", "http://localhost:3120"),
		])
		.unwrap()
		.unwrap();
		assert_eq!(op.email, "ann@example.com");
		assert_eq!(op.permissions, sa_panel::testing::operator());
		let listed = dev(&[("PANEL_DEV_SIGN_IN", "sa:sites:work:read, sa:sites:work:leads:edit"), ("PANEL_PUBLIC_ORIGIN", "http://localhost")])
			.unwrap()
			.unwrap();
		assert_eq!(
			listed.permissions,
			["sa:sites:work:leads:edit", "sa:sites:work:read"]
				.into_iter()
				.chain(sa_auth::SA_EVERYONE.members.iter().copied())
				.collect()
		);
		assert!(dev(&[("PANEL_DEV_SIGN_IN", "sa:admin"), ("PANEL_PUBLIC_ORIGIN", "http://localhost")]).is_ok(), "port optional");
		let e = format!(
			"{}",
			dev(&[("PANEL_DEV_SIGN_IN", "sa:sites:work:read,sa:sites:work:nope"), ("PANEL_PUBLIC_ORIGIN", "http://localhost")]).unwrap_err()
		);
		assert!(e.contains("`sa:sites:work:nope`"), "the unknown one named: {e}");
		assert!(dev(&[("PANEL_DEV_SIGN_IN", "admin"), ("PANEL_PUBLIC_ORIGIN", "http://localhost")]).is_err(), "the roles are gone");
		let none = dev(&[("PANEL_DEV_SIGN_IN", "none"), ("PANEL_PUBLIC_ORIGIN", "http://localhost")]).unwrap().unwrap();
		assert_eq!(none.permissions.iter().count(), 0);

		for origin in [
			"https://sa.evinvest.ltd",
			"http://sa.evinvest.ltd",
			"https://localhost:59120",
			"http://localhost.evil.example:59120",
			"http://127.0.0.1.nip.io:59120",
			"http://10.0.0.5:59120",
			"http://0.0.0.0:59120",
			"http://127.0.0.1:59120/panel",
			"http://u:p@127.0.0.1:59120",
			"127.0.0.1:59120",
		] {
			let e = format!("{}", dev(&[("PANEL_DEV_SIGN_IN", "sa:admin"), ("PANEL_PUBLIC_ORIGIN", origin)]).unwrap_err());
			assert!(e.contains("PANEL_PUBLIC_ORIGIN must be http://localhost"), "{origin}: {e}");
		}
		let e = format!("{}", dev(&[("PANEL_DEV_SIGN_IN", "sa:admin")]).unwrap_err());
		assert!(e.contains("needs PANEL_PUBLIC_ORIGIN"), "{e}");
		let e = format!(
			"{}",
			dev(&[
				("PANEL_DEV_SIGN_IN", "sa:admin"),
				("PANEL_PUBLIC_ORIGIN", "http://127.0.0.1:59120"),
				("CONCIERGE_GRPC_ADDR", "http://localhost:55670")
			])
			.unwrap_err()
		);
		assert!(e.contains("unset CONCIERGE_GRPC_ADDR"), "{e}");
	}

	#[test]
	fn dev_sign_in_is_refused_in_production() {
		let key = "0".repeat(64);
		let secret = "s".repeat(40);
		let prod = |profile: &str| {
			from(&[
				("APP_ENV", profile),
				("PANEL_DB_PATH", "/data/panel.db"),
				("PANEL_HISTORY_DB_PATH", "/data/queries_history.db"),
				("PANEL_DATA_KEY", &key),
				("PANEL_PUBLIC_ORIGIN", "http://127.0.0.1:59120"),
				("CONCIERGE_PUBLIC_ORIGIN", "https://evinvest.ltd"),
				("CONCIERGE_GRPC_ADDR", "http://concierge:55670"),
				("RP_CLIENT_SECRET_SA", &secret),
				("PANEL_ASSERTION_KEY", "k1:AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8="),
				("PANEL_REVIEW_ARCHIVE_URL", "http://review-archive:59110"),
				("PANEL_PLAYBOOK_URL", "http://playbook-web.personal:59082"),
				("PANEL_SITES_URL", "http://sites-panel:59121"),
				("CREDITS_START_CAP_MULTIPLE", "1"),
				BANKING[0],
				BANKING[1],
				BANKING[2],
				BANKING[3],
				BANKING[4],
				BANKING[5],
				CUSTODY[0],
				CUSTODY[1],
				CUSTODY[2],
				CUSTODY[3],
				("PANEL_DEV_SIGN_IN", "sa:admin"),
			])
			.unwrap()
			.dev_sign_in()
		};
		for profile in ["production", "staging"] {
			let e = format!("{}", prod(profile).unwrap_err());
			assert!(e.contains("must never be set outside development"), "{profile}: {e}");
		}
	}
}
