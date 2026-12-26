//! A profile replica (docs/ARCHITECTURE.md, Profile replica). Upstream: the slice a subject's replica opens on,
//! the rows it pushes applied. A replica: the link to upstream, what it pulls and when it pushes.

use std::{
	collections::BTreeMap,
	path::{Path, PathBuf},
	time::Duration,
};

use eyre::WrapErr;
use jiff::Timestamp;
use sa_core::prices::Unpaid;
use sa_wire::prices::Item;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::{
	Panel,
	store::{
		Store,
		replica::{self, Applied, Head, Migration, Pushed, Resolution},
	},
	wallet::{Asked, Taken},
};

/// How upstream's `ErrorCode` says the SA account is what lacks.
pub const SA_BALANCE_SHORT: &str = "sa_balance_short";
/// Rows in one push.
const BATCH: i64 = 200;

/// What a replica pushes: its rows, against upstream's migrations as it last saw them.
#[derive(Deserialize, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ReplicaPush")]
pub struct Push {
	pub migrations: Vec<Migration>,
	pub rows: Vec<Pushed>,
}

/// A replica's link to upstream: its grant's refresh token in a file of its own (0600), rotated in place.
pub struct Upstream {
	origin: url::Url,
	subject: Uuid,
	file: PathBuf,
	http: reqwest::Client,
	access: Mutex<Option<(String, Timestamp)>>,
}
impl Upstream {
	pub fn open(file: PathBuf) -> eyre::Result<Self> {
		let link = Link::read(&file)?;
		let _ = rustls::crypto::ring::default_provider().install_default(); //IGNORED_ERROR: Err is "a provider is already installed", which is all reqwest needs
		Ok(Self {
			origin: link.origin,
			subject: link.subject,
			file,
			// what the replica passes through is passed as it came, encoded or not
			http: reqwest::Client::builder()
				.timeout(Duration::from_secs(300))
				.no_gzip()
				.no_brotli()
				.no_deflate()
				.no_zstd()
				.build()
				.wrap_err("an HTTP client")?,
			access: Mutex::new(None),
		})
	}

	pub fn origin(&self) -> &url::Url {
		&self.origin
	}

	/// Whose account this replica is: the dev sign-in acts in it.
	pub fn subject(&self) -> Uuid {
		self.subject
	}

	/// An access token with a minute left at least: the refresh token rotated, its successor written before it is used.
	async fn access(&self) -> eyre::Result<String> {
		let mut held = self.access.lock().await;
		if let Some((token, until)) = &*held
			&& Timestamp::now() + jiff::SignedDuration::from_mins(1) < *until
		{
			return Ok(token.clone());
		}
		let mut link = Link::read(&self.file)?;
		let res = self
			.http
			.post(link.origin.join("/mcp/token")?)
			.form(&[("grant_type", "refresh_token"), ("client_id", &link.client_id), ("refresh_token", &link.refresh)])
			.send()
			.await
			.wrap_err("asking upstream for a token")?;
		eyre::ensure!(
			res.status().is_success(),
			"upstream refused the link's refresh ({}): link again (`panel replica link`)",
			res.status()
		);
		let t: Tokens = res.json().await.wrap_err("upstream's tokens")?;
		link.refresh = t.refresh_token;
		link.write(&self.file)?;
		*held = Some((t.access_token.clone(), Timestamp::now() + jiff::SignedDuration::from_secs(t.expires_in)));
		Ok(t.access_token)
	}

	async fn send(&self, req: reqwest::RequestBuilder) -> eyre::Result<reqwest::Response> {
		req.bearer_auth(self.access().await?).send().await.wrap_err("asking upstream")
	}

	/// `method path_and_query` of upstream as the link's account, its headers and body the caller's to add.
	pub async fn to(&self, method: reqwest::Method, path_and_query: &str) -> eyre::Result<reqwest::RequestBuilder> {
		Ok(self.http.request(method, self.origin.join(path_and_query)?).bearer_auth(self.access().await?))
	}

	pub async fn get(&self, path: &str) -> eyre::Result<reqwest::Response> {
		let res = self.send(self.http.get(self.origin.join(&format!("/api/v1{path}"))?)).await?;
		eyre::ensure!(res.status().is_success(), "upstream answered GET {path} {}", res.status());
		Ok(res)
	}

	async fn post<B: Serialize>(&self, path: &str, body: &B) -> eyre::Result<reqwest::Response> {
		self.send(self.http.post(self.origin.join(&format!("/api/v1{path}"))?).json(body)).await
	}

	/// Upstream's queries cache and `store`'s each given every version the other holds and it lacks: how many went
	/// up, and came down.
	pub async fn sync_queries(&self, store: &Store) -> eyre::Result<(usize, usize)> {
		const BATCH: usize = 16 << 20; // under upstream's body limit
		let theirs = self.get("/replica/queries").await?.bytes().await.wrap_err("upstream's index")?;
		let up = store.queries_lacking(&theirs).await?;
		let mut lines = up.split_inclusive(|b| *b == b'\n').peekable();
		let mut gave = 0;
		while lines.peek().is_some() {
			let mut batch = Vec::new();
			while let Some(line) = lines.next_if(|l| batch.is_empty() || batch.len() + l.len() <= BATCH) {
				batch.extend_from_slice(line);
			}
			let res = self.send(self.http.post(self.origin.join("/api/v1/replica/queries/import")?).body(batch)).await?;
			eyre::ensure!(res.status().is_success(), "upstream answered the import {}: {}", res.status(), res.text().await?);
			gave += res.json::<usize>().await.wrap_err("upstream's count")?;
		}
		let ours = store.queries_index_lines().await?;
		let res = self.send(self.http.post(self.origin.join("/api/v1/replica/queries/export")?).body(ours)).await?;
		eyre::ensure!(res.status().is_success(), "upstream answered the export {}: {}", res.status(), res.text().await?);
		let took = store.queries_take(&res.bytes().await.wrap_err("upstream's export")?).await?;
		Ok((gave, took))
	}

	pub async fn head(&self) -> eyre::Result<Head> {
		self.get("/replica/head").await?.json().await.wrap_err("upstream's head")
	}

	/// Opens this database as a replica of upstream as it is now. With `base`, every row is its base: just pulled.
	pub async fn install(&self, store: &Store, base: bool) -> eyre::Result<()> {
		let head = self.head().await?;
		let mut conn = store.pool().acquire().await.wrap_err("a connection to install the replica")?;
		let unsynced = replica::install(&mut conn, &head).await?;
		if base {
			replica::base_all(&mut conn).await?;
		}
		drop(conn);
		// its own costs never come down: each item priced at upstream's price, at cost
		let prices: Vec<(Item, i64)> = self.get("/replica/prices").await?.json().await.wrap_err("upstream's prices")?;
		let now = Timestamp::now();
		let mut tx = store.begin_write().await?;
		for (item, price) in &prices {
			crate::store::tokens::set_multiplier(&mut tx, *item, 1000, "upstream", now).await?;
			crate::store::usage::set_cost(&mut tx, *item, *price, "upstream", now).await?;
		}
		tx.commit().await.wrap_err("committing upstream's prices")?;
		tracing::info!(upstream = %self.origin, rev = head.rev, ?unsynced, "a replica of upstream");
		Ok(())
	}

	/// `asked` taken from the subject's money upstream, priced there; its refusal as upstream said it.
	pub(crate) async fn spend(&self, asked: &Asked) -> eyre::Result<Result<Taken, Unpaid>> {
		let res = self.post("/replica/spend", asked).await?;
		let status = res.status();
		if status.is_success() {
			return Ok(Ok(res.json().await.wrap_err("upstream's spend")?));
		}
		let body: serde_json::Value = res.json().await.wrap_err_with(|| format!("upstream's refusal of a spend, {status}"))?;
		let why = body["error"]
			.as_str()
			.ok_or_else(|| eyre::eyre!("upstream refused a spend {status} without saying why: {body}"))?;
		match status {
			reqwest::StatusCode::PAYMENT_REQUIRED | reqwest::StatusCode::SERVICE_UNAVAILABLE => Ok(Err(Unpaid {
				why: why.to_owned(),
				sa_balance: body["code"] == SA_BALANCE_SHORT,
			})),
			_ => eyre::bail!("upstream refused a spend {status}: {why}"),
		}
	}

	/// Pushes what waits, one batch; how many rows went. Upstream moved: its head read again, none went.
	pub async fn flush(&self, store: &Store) -> eyre::Result<usize> {
		let mut conn = store.pool().acquire().await.wrap_err("a connection to push")?;
		let pending = replica::pending(&mut conn, BATCH).await?;
		if pending.is_empty() {
			return Ok(0);
		}
		let rows = replica::pushed(&mut conn, &pending).await?;
		let head: String = sqlx::query_scalar("SELECT head FROM replica_upstream WHERE id = 1")
			.fetch_one(&mut *conn)
			.await
			.wrap_err("upstream's head as last seen")?;
		let head: Head = serde_json::from_str(&head).wrap_err("upstream's head as last seen")?;
		drop(conn);
		let res = self.post("/replica/push", &Push { migrations: head.migrations, rows }).await?;
		if res.status() == reqwest::StatusCode::CONFLICT {
			tracing::info!("upstream moved: its head read again");
			self.install(store, false).await?;
			return Ok(0);
		}
		eyre::ensure!(res.status().is_success(), "upstream answered a push {}", res.status());
		let answers: Vec<Applied> = res.json().await.wrap_err("upstream's answers")?;
		let mut conn = store.pool().acquire().await.wrap_err("a connection to settle a push")?;
		replica::settle(&mut conn, &pending, answers).await?;
		Ok(pending.len())
	}

	/// Pushes until nothing but conflicts waits.
	pub async fn drain(&self, store: &Store) -> eyre::Result<usize> {
		let mut sent = 0;
		loop {
			match self.flush(store).await? {
				0 => return Ok(sent),
				n => sent += n,
			}
		}
	}

	/// Pushes once something useful happened: a row only added at once, the rest once the outbox is quiet.
	pub async fn run(&self, store: &Store, mut stopped: tokio::sync::watch::Receiver<bool>) {
		loop {
			let waited = async {
				let mut conn = store.pool().acquire().await.wrap_err("a connection to read the outbox")?;
				replica::due(&mut conn, Timestamp::now()).await
			};
			let pause = match waited.await {
				Ok(true) => match self.drain(store).await {
					Ok(n) => {
						tracing::info!(rows = n, "pushed upstream");
						Duration::from_secs(2)
					}
					Err(e) => {
						tracing::warn!(error = format!("{e:#}"), "a push failed; again in 30 s");
						Duration::from_secs(30)
					}
				},
				Ok(false) => Duration::from_secs(2),
				Err(e) => {
					tracing::warn!(error = format!("{e:#}"), "reading the outbox failed; again in 30 s");
					Duration::from_secs(30)
				}
			};
			tokio::select! {
				() = tokio::time::sleep(pause) => {}
				_ = stopped.wait_for(|s| *s) => return,
			}
		}
	}

	pub async fn state(&self, store: &Store) -> eyre::Result<State> {
		let mut conn = store.pool().acquire().await.wrap_err("a connection for the replica")?;
		let head: String = sqlx::query_scalar("SELECT head FROM replica_upstream WHERE id = 1")
			.fetch_one(&mut *conn)
			.await
			.wrap_err("upstream's head")?;
		let head: Head = serde_json::from_str(&head).wrap_err("upstream's head")?;
		let unsynced: Vec<String> = sqlx::query_scalar("SELECT tbl FROM replica_unsynced ORDER BY tbl")
			.fetch_all(&mut *conn)
			.await
			.wrap_err("what does not sync")?;
		let accepted = sqlx::query_scalar("SELECT tbl FROM replica_accepted ORDER BY tbl")
			.fetch_all(&mut *conn)
			.await
			.wrap_err("what was accepted")?;
		let pending = sqlx::query_scalar("SELECT count(*) FROM upstream_outbox WHERE conflict_at IS NULL")
			.fetch_one(&mut *conn)
			.await
			.wrap_err("what waits")?;
		let held: Vec<(String, String, Option<String>, bool)> =
			sqlx::query_as("SELECT tbl, pk, why, why IS NULL AND theirs IS NULL FROM upstream_outbox WHERE conflict_at IS NOT NULL ORDER BY conflict_at")
				.fetch_all(&mut *conn)
				.await
				.wrap_err("the conflicts")?;
		let section = |tbl: &str| replica::table(tbl).map_or("Other", |t| t.section).to_owned();
		let mut sections: BTreeMap<String, Vec<String>> = BTreeMap::new();
		for tbl in unsynced
			.into_iter()
			.filter(|t| replica::table(t).is_some_and(|t| matches!(t.class, replica::Class::Owned { .. } | replica::Class::Appended { .. })))
		{
			sections.entry(section(&tbl)).or_default().push(tbl);
		}
		Ok(State {
			upstream: self.origin.to_string(),
			rev: head.rev,
			unsynced: sections.into_iter().map(|(section, tables)| Section { section, tables }).collect(),
			accepted,
			pending,
			conflicts: held
				.into_iter()
				.map(|(tbl, pk, why, gone)| Conflict {
					section: section(&tbl),
					tbl,
					pk,
					why,
					gone,
				})
				.collect(),
		})
	}

	/// Agrees to write `tables` though they do not sync; `false`: one of them syncs.
	pub async fn accept(&self, store: &Store, tables: &[String]) -> eyre::Result<bool> {
		let mut tx = store.begin_write().await?;
		for t in tables {
			let unsynced: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM replica_unsynced WHERE tbl = ?1)")
				.bind(t)
				.fetch_one(&mut *tx)
				.await
				.wrap_err("whether a table syncs")?;
			if !unsynced {
				return Ok(false);
			}
			sqlx::query("INSERT INTO replica_accepted (tbl) VALUES (?1) ON CONFLICT DO NOTHING")
				.bind(t)
				.execute(&mut *tx)
				.await
				.wrap_err("accepting a table")?;
		}
		tx.commit().await.wrap_err("committing what was accepted")?;
		Ok(true)
	}

	//@codestyle::skip(swappable-args)
	/// Resolves a row upstream did not take: `take` upstream's rows of its section in place of this side's, else keep
	/// this one; `false`: no such conflict.
	pub async fn resolve(&self, store: &Store, tbl: &str, pk: &str, take: bool) -> eyre::Result<bool> {
		let how = if take {
			let res = self.post("/replica/section", &SectionAsked { tbl: tbl.to_owned() }).await?;
			eyre::ensure!(res.status().is_success(), "upstream answered a section {}", res.status());
			Resolution::Take(res.json().await.wrap_err("upstream's section")?)
		} else {
			Resolution::Keep
		};
		let mut conn = store.pool().acquire().await.wrap_err("a connection to resolve")?;
		replica::resolve(&mut conn, tbl, pk, how).await
	}
}

impl std::fmt::Debug for Upstream {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.debug_struct("Upstream")
			.field("origin", &self.origin.as_str())
			.field("file", &self.file)
			.finish_non_exhaustive()
	}
}

/// The link's file.
#[derive(Deserialize, Serialize)]
pub struct Link {
	pub origin: url::Url,
	pub client_id: String,
	pub refresh: String,
	/// The account the grant acts in.
	pub subject: Uuid,
}

impl Link {
	pub fn write(&self, file: &Path) -> eyre::Result<()> {
		use std::{io::Write, os::unix::fs::OpenOptionsExt};
		let tmp = file.with_extension("new");
		let mut f = std::fs::OpenOptions::new()
			.write(true)
			.create(true)
			.truncate(true)
			.mode(0o600)
			.open(&tmp)
			.wrap_err_with(|| format!("writing {}", tmp.display()))?;
		f.write_all(&serde_json::to_vec(self)?).wrap_err("writing the link")?;
		f.sync_all().wrap_err("syncing the link")?;
		std::fs::rename(&tmp, file).wrap_err_with(|| format!("moving the link to {}", file.display()))
	}

	fn read(file: &Path) -> eyre::Result<Self> {
		serde_json::from_slice(&std::fs::read(file).wrap_err_with(|| format!("reading {}", file.display()))?).wrap_err_with(|| format!("{} is no link", file.display()))
	}
}

/// What `/mcp/token` answers.
#[derive(Deserialize)]
pub struct Tokens {
	pub access_token: String,
	pub refresh_token: String,
	pub expires_in: i64,
}

/// What a person sees of a replica.
#[derive(Serialize, schemars::JsonSchema)]
#[schemars(rename = "ReplicaState")]
pub struct State {
	pub upstream: String,
	/// The commit upstream was built from; `None`: a build outside Nix.
	pub rev: Option<String>,
	/// Tables a migration of one side alone names, by the section they are in: their writes stay here.
	pub unsynced: Vec<Section>,
	/// Of those, the ones the person agreed to write anyway.
	pub accepted: Vec<String>,
	/// Rows waiting to go up.
	pub pending: i64,
	pub conflicts: Vec<Conflict>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[schemars(rename = "ReplicaSection")]
pub struct Section {
	pub section: String,
	pub tables: Vec<String>,
}

/// A row upstream did not take.
#[derive(Serialize, schemars::JsonSchema)]
#[schemars(rename = "ReplicaConflict")]
pub struct Conflict {
	pub tbl: String,
	pub pk: String,
	pub section: String,
	/// Upstream refused it, saying why; `None`: upstream's row changed since this one's base.
	pub why: Option<String>,
	/// Upstream's row is gone.
	pub gone: bool,
}

impl Panel {
	/// The subject's slice of the database written to `to` (absent), whoever acts in it among its people: a SQLite file
	/// at this build's schema.
	pub async fn replica_slice(&self, subject: Uuid, actor: Option<Uuid>, to: &Path) -> eyre::Result<()> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a slice")?;
		replica::slice(&mut conn, subject, actor, to).await
	}

	/// What this build is at.
	/// Every item's price a unit now, what a replica prices its own reach checks by.
	pub async fn replica_prices(&self) -> eyre::Result<Vec<(Item, i64)>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for the prices")?;
		Ok(crate::store::tokens::rates(&mut conn).await?.into_iter().map(|(i, r)| (i, r.price())).collect())
	}

	pub async fn replica_head(&self) -> eyre::Result<Head> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for the schema")?;
		Ok(Head {
			rev: option_env!("PANEL_BUILD_REV").map(str::to_owned),
			migrations: replica::migrations(),
			schema: replica::schema(&mut conn).await?,
		})
	}

	/// A replica's rows, for `subject`; `None`: it saw other migrations than this build's, and must look again.
	pub async fn replica_push(&self, subject: Uuid, push: Push) -> eyre::Result<Option<Vec<Applied>>> {
		if push.migrations != replica::migrations() {
			return Ok(None);
		}
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a push")?;
		Ok(Some(replica::apply(&mut conn, subject, push.rows).await?))
	}

	/// Every row of `tbl`'s section the subject's replica holds, as it is here; `None`: no section that syncs.
	pub async fn replica_section(&self, subject: Uuid, tbl: &str) -> eyre::Result<Option<replica::Section>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a section")?;
		replica::section(&mut conn, subject, tbl).await
	}

	pub fn upstream(&self) -> Option<&Upstream> {
		self.upstream.as_deref()
	}
}

/// `POST /replica/section`.
#[derive(Deserialize, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ReplicaSectionAsked")]
pub struct SectionAsked {
	/// A table of the section.
	pub tbl: String,
}
