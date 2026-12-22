//! What of `panel.db` a profile replica holds, and what of it goes back up (docs/ARCHITECTURE.md, Profile
//! replica): every table is in [`TABLES`], none by default. A table's predicates are SQL over its own row,
//! `?1` the subject's user id.

use std::{
	collections::{BTreeMap, BTreeSet},
	path::Path,
};

use eyre::WrapErr;
use serde::{Deserialize, Serialize};
use sqlx::{AssertSqlSafe, Connection, SqliteConnection, sqlite::SqliteConnectOptions};
use uuid::Uuid;

pub const TABLES: &[Table] = &[
	Table {
		name: "_litestream_lock",
		section: "Replication",
		class: Class::Prod,
	},
	Table {
		name: "_litestream_seq",
		section: "Replication",
		class: Class::Prod,
	},
	Table {
		name: "_sqlx_migrations",
		section: "Schema",
		class: Class::Shared,
	},
	Table {
		name: "access_requests",
		section: "Access",
		class: Class::Prod,
	},
	Table {
		name: "alert_access",
		section: "Alerts",
		class: Class::Prod,
	},
	Table {
		name: "alert_destinations",
		section: "Alerts",
		class: Class::Prod,
	},
	Table {
		name: "alert_feeds",
		section: "Alerts",
		class: Class::Prod,
	},
	Table {
		name: "alert_hours",
		section: "Alerts",
		class: Class::Owned {
			down: "user_id = ?1",
			up: "user_id = ?1",
		},
	},
	Table {
		name: "alert_inbox",
		section: "Alerts",
		class: Class::Prod,
	},
	Table {
		name: "alert_lead_steps",
		section: "Alerts",
		class: Class::Owned {
			down: "user_id = ?1",
			up: "user_id = ?1",
		},
	},
	Table {
		name: "alert_notes",
		section: "Alerts",
		class: Class::Prod,
	},
	Table {
		name: "alert_outbox",
		section: "Alerts",
		class: Class::Prod,
	},
	Table {
		name: "alert_pauses",
		section: "Alerts",
		class: Class::Prod,
	},
	Table {
		name: "alert_proofs",
		section: "Alerts",
		class: Class::Prod,
	},
	Table {
		name: "alert_rules",
		section: "Alerts",
		class: Class::Prod,
	},
	Table {
		name: "alert_tests",
		section: "Alerts",
		class: Class::Prod,
	},
	Table {
		name: "alert_tiers",
		section: "Alerts",
		class: Class::Owned {
			down: "user_id = ?1",
			up: "user_id = ?1",
		},
	},
	Table {
		name: "api_keys",
		section: "Connections",
		class: Class::Prod,
	},
	Table {
		name: "areas",
		section: "Areas",
		class: Class::Shared,
	},
	Table {
		name: "assistant_chats",
		section: "Assistant",
		class: Class::Owned {
			down: "owner = ?1",
			up: "owner = ?1",
		},
	},
	Table {
		name: "assistant_marks",
		section: "Assistant",
		class: Class::Owned {
			down: "user_id = ?1 AND chat IN (SELECT id FROM assistant_chats WHERE owner = ?1)",
			up: "user_id = ?1 AND chat IN (SELECT id FROM assistant_chats WHERE owner = ?1)",
		},
	},
	Table {
		name: "assistant_members",
		section: "Assistant",
		class: Class::Owned {
			down: "chat IN (SELECT id FROM assistant_chats WHERE owner = ?1)",
			up: "chat IN (SELECT id FROM assistant_chats WHERE owner = ?1)",
		},
	},
	Table {
		name: "brands",
		section: "Brands",
		class: Class::Owned {
			down: "owner = ?1",
			up: "owner = ?1",
		},
	},
	Table {
		name: "categories",
		section: "Categories",
		class: Class::Owned {
			down: "owner = ?1",
			up: "owner = ?1",
		},
	},
	Table {
		name: "category_moves",
		section: "Categories",
		class: Class::Appended {
			down: "owner = ?1",
			up: "owner = ?1",
		},
	},
	Table {
		name: "category_versions",
		section: "Categories",
		class: Class::Appended {
			down: "author = ?1 OR id IN (SELECT head FROM categories WHERE owner = ?1) OR id IN (SELECT from_version FROM category_moves WHERE owner = ?1) OR id IN (SELECT to_version FROM category_moves WHERE owner = ?1) OR id IN (SELECT version FROM listing_versions)",
			up: "author = ?1",
		},
	},
	Table {
		name: "charge_cursors",
		section: "Tokens",
		class: Class::Shared,
	},
	Table {
		name: "concierge_cursors",
		section: "Sign-in",
		class: Class::Prod,
	},
	Table {
		name: "consumed_states",
		section: "Sign-in",
		class: Class::Prod,
	},
	Table {
		name: "debits",
		section: "Tokens",
		class: Class::Prod,
	},
	Table {
		name: "dock_layouts",
		section: "Layouts",
		class: Class::Owned {
			down: "user_id = ?1",
			up: "user_id = ?1",
		},
	},
	Table {
		name: "gmail_browsers",
		section: "Browsers",
		class: Class::Prod,
	},
	Table {
		name: "gmail_business",
		section: "Gmails",
		class: Class::Prod,
	},
	Table {
		name: "gmail_imap",
		section: "Mail",
		class: Class::Prod,
	},
	Table {
		name: "gmail_inbox_cursors",
		section: "Mail",
		class: Class::Prod,
	},
	Table {
		name: "gmail_maps_keys",
		section: "Gmails",
		class: Class::Prod,
	},
	Table {
		name: "gmail_watch",
		section: "Gmails",
		class: Class::Prod,
	},
	Table {
		name: "gmails",
		section: "Gmails",
		class: Class::Owned {
			down: "owner = ?1 OR id IN (SELECT gmail_id FROM gmbs WHERE owner = ?1)",
			up: "owner = ?1",
		},
	},
	Table {
		name: "gmb_documents",
		section: "Documents",
		class: Class::Prod,
	},
	Table {
		name: "gmb_events",
		section: "GBPs",
		class: Class::Appended {
			down: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
			up: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
		},
	},
	Table {
		name: "gmb_mail_auto",
		section: "Mail",
		class: Class::Owned {
			down: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
			up: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
		},
	},
	Table {
		name: "gmb_notes",
		section: "GBPs",
		class: Class::Owned {
			down: "user_id = ?1 AND gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
			up: "user_id = ?1 AND gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
		},
	},
	Table {
		name: "gmb_photos",
		section: "GBPs",
		class: Class::Owned {
			down: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
			up: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
		},
	},
	Table {
		name: "gmb_spots",
		section: "GBPs",
		class: Class::Owned {
			down: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
			up: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
		},
	},
	Table {
		name: "gmb_watch",
		section: "GBPs",
		class: Class::Prod,
	},
	Table {
		name: "gmb_watch_cursor",
		section: "GBPs",
		class: Class::Prod,
	},
	Table {
		name: "gmbs",
		section: "GBPs",
		class: Class::Owned {
			down: "owner = ?1",
			up: "owner = ?1",
		},
	},
	Table {
		name: "gmbs_off",
		section: "GBPs",
		class: Class::Owned {
			down: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
			up: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
		},
	},
	Table {
		name: "google_bills",
		section: "Meters",
		class: Class::Prod,
	},
	Table {
		name: "google_holds",
		section: "Meters",
		class: Class::Prod,
	},
	Table {
		name: "kit_draft_places",
		section: "Review kit",
		class: Class::Owned {
			down: "draft_id IN (SELECT id FROM kit_drafts WHERE owner = ?1)",
			up: "draft_id IN (SELECT id FROM kit_drafts WHERE owner = ?1)",
		},
	},
	Table {
		name: "kit_drafts",
		section: "Review kit",
		class: Class::Owned {
			down: "owner = ?1",
			up: "owner = ?1",
		},
	},
	Table {
		name: "kit_members",
		section: "Review kit",
		class: Class::Owned {
			down: "kit_id IN (SELECT id FROM kits WHERE owner = ?1)",
			up: "kit_id IN (SELECT id FROM kits WHERE owner = ?1)",
		},
	},
	Table {
		name: "kit_offered",
		section: "Review kit",
		class: Class::Owned {
			down: "view_id IN (SELECT id FROM kit_views WHERE gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1))",
			up: "view_id IN (SELECT id FROM kit_views WHERE gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1))",
		},
	},
	Table {
		name: "kit_photo_uses",
		section: "Review kit",
		class: Class::Owned {
			down: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
			up: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
		},
	},
	Table {
		name: "kit_photos",
		section: "Review kit",
		class: Class::Owned {
			down: "brand_id IN (SELECT id FROM brands WHERE owner = ?1)",
			up: "brand_id IN (SELECT id FROM brands WHERE owner = ?1)",
		},
	},
	Table {
		name: "kit_posted",
		section: "Review kit",
		class: Class::Owned {
			down: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
			up: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
		},
	},
	Table {
		name: "jobs_cursor",
		section: "Review kit",
		class: Class::Prod,
	},
	Table {
		name: "jobs_followed",
		section: "Review kit",
		class: Class::Referenced {
			own: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
		},
	},
	Table {
		name: "kit_posted_cursor",
		section: "Review kit",
		class: Class::Prod,
	},
	Table {
		name: "kit_shown",
		section: "Review kit",
		class: Class::Appended {
			down: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
			up: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
		},
	},
	Table {
		name: "kit_targets",
		section: "Review kit",
		class: Class::Owned {
			down: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
			up: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
		},
	},
	Table {
		name: "kit_uses",
		section: "Review kit",
		class: Class::Owned {
			down: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
			up: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
		},
	},
	Table {
		name: "kit_views",
		section: "Review kit",
		class: Class::Owned {
			down: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
			up: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
		},
	},
	Table {
		name: "kits",
		section: "Review kit",
		class: Class::Owned {
			down: "owner = ?1",
			up: "owner = ?1",
		},
	},
	Table {
		name: "library_seen",
		section: "Library",
		class: Class::Owned { down: "user = ?1", up: "user = ?1" },
	},
	Table {
		name: "listing_versions",
		section: "Library",
		class: Class::Appended {
			down: "1",
			up: "listing IN (SELECT id FROM listings WHERE author = ?1)",
		},
	},
	Table {
		name: "listings",
		section: "Library",
		class: Class::Owned { down: "1", up: "author = ?1" },
	},
	Table {
		name: "mail_cases",
		section: "Mail",
		class: Class::Prod,
	},
	Table {
		name: "mail_drafts",
		section: "Mail",
		class: Class::Prod,
	},
	Table {
		name: "mail_given",
		section: "Mail",
		class: Class::Prod,
	},
	Table {
		name: "mail_settings",
		section: "Mail",
		class: Class::Owned {
			down: "user_id = ?1",
			up: "user_id = ?1",
		},
	},
	Table {
		name: "mail_stuck",
		section: "Mail",
		class: Class::Prod,
	},
	Table {
		name: "mails",
		section: "Mail",
		class: Class::Prod,
	},
	Table {
		name: "mcp_codes",
		section: "Connections",
		class: Class::Prod,
	},
	Table {
		name: "mcp_grants",
		section: "Connections",
		class: Class::Prod,
	},
	Table {
		name: "mcp_tokens",
		section: "Connections",
		class: Class::Prod,
	},
	Table {
		name: "meter_readings",
		section: "Meters",
		class: Class::Prod,
	},
	Table {
		name: "oauth_clients",
		section: "Connections",
		class: Class::Prod,
	},
	Table {
		name: "placement_pulls",
		section: "Studies",
		class: Class::Prod,
	},
	Table {
		name: "premises",
		section: "Premises",
		class: Class::Owned {
			down: "owner = ?1",
			up: "owner = ?1",
		},
	},
	Table {
		name: "published_studies",
		section: "Studies",
		class: Class::Appended { down: "1", up: "author = ?1" },
	},
	Table {
		name: "queries_cache",
		section: "Queries cache",
		class: Class::Prod,
	},
	Table {
		name: "queries_cache_claims",
		section: "Queries cache",
		class: Class::Prod,
	},
	Table {
		name: "queries_cache_legacy",
		section: "Queries cache",
		class: Class::Prod,
	},
	Table {
		name: "queries_cache_nodes",
		section: "Queries cache",
		class: Class::Prod,
	},
	Table {
		name: "rank_scan_actions",
		section: "Rank scans",
		class: Class::Owned {
			down: "scan IN (SELECT id FROM rank_scans WHERE gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1))",
			up: "scan IN (SELECT id FROM rank_scans WHERE gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1))",
		},
	},
	Table {
		name: "rank_scan_batches",
		section: "Rank scans",
		class: Class::Owned {
			down: "by = ?1 OR id IN (SELECT batch FROM rank_scans WHERE gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1))",
			up: "by = ?1",
		},
	},
	Table {
		name: "rank_scan_cells",
		section: "Rank scans",
		class: Class::Owned {
			down: "scan IN (SELECT id FROM rank_scans WHERE gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1))",
			up: "scan IN (SELECT id FROM rank_scans WHERE gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1))",
		},
	},
	Table {
		name: "rank_scan_schedules",
		section: "Rank scans",
		class: Class::Owned {
			down: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
			up: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
		},
	},
	Table {
		name: "rank_scans",
		section: "Rank scans",
		class: Class::Owned {
			down: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
			up: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
		},
	},
	Table {
		name: "replica_accepted",
		section: "Replica",
		class: Class::Prod,
	},
	Table {
		name: "replica_base",
		section: "Replica",
		class: Class::Prod,
	},
	Table {
		name: "replica_blocks",
		section: "Replica",
		class: Class::Prod,
	},
	Table {
		name: "replica_unsynced",
		section: "Replica",
		class: Class::Prod,
	},
	Table {
		name: "replica_upstream",
		section: "Replica",
		class: Class::Prod,
	},
	Table {
		name: "review_drafts",
		section: "Reviews",
		class: Class::Owned {
			down: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
			up: "gmb_id IN (SELECT id FROM gmbs WHERE owner = ?1)",
		},
	},
	Table {
		name: "scope_users",
		section: "Sign-in",
		class: Class::Prod,
	},
	Table {
		name: "sessions",
		section: "Sign-in",
		class: Class::Prod,
	},
	Table {
		name: "sources",
		section: "Sources",
		class: Class::Prod,
	},
	Table {
		name: "telegram_destinations",
		section: "Alerts",
		class: Class::Prod,
	},
	Table {
		name: "telegram_link_tokens",
		section: "Alerts",
		class: Class::Prod,
	},
	Table {
		name: "telegram_poller",
		section: "Alerts",
		class: Class::Prod,
	},
	Table {
		name: "telegram_replies",
		section: "Alerts",
		class: Class::Prod,
	},
	Table {
		name: "token_kickbacks",
		section: "Tokens",
		class: Class::Money { down: "user_id = ?1" },
	},
	Table {
		name: "token_ledger",
		section: "Tokens",
		class: Class::Money { down: "user_id = ?1" },
	},
	Table {
		name: "token_rates",
		section: "Tokens",
		class: Class::Prod,
	},
	Table {
		name: "token_multipliers",
		section: "Tokens",
		class: Class::Prod,
	},
	Table {
		name: "trash_settings",
		section: "Trash",
		class: Class::Owned {
			down: "user_id = ?1",
			up: "user_id = ?1",
		},
	},
	Table {
		name: "unit_costs",
		section: "Tokens",
		class: Class::Prod,
	},
	Table {
		name: "usage",
		section: "Meters",
		class: Class::Prod,
	},
	Table {
		name: "upstream_outbox",
		section: "Replica",
		class: Class::Prod,
	},
	Table {
		name: "usage_cursors",
		section: "Meters",
		class: Class::Prod,
	},
	Table {
		name: "user_claude",
		section: "Models",
		class: Class::Prod,
	},
	Table {
		name: "user_multilogin",
		section: "Browsers",
		class: Class::Prod,
	},
	Table {
		name: "user_openai",
		section: "Models",
		class: Class::Prod,
	},
	Table {
		name: "user_settings",
		section: "Settings",
		class: Class::Owned {
			down: "user_id = ?1",
			up: "user_id = ?1",
		},
	},
	Table {
		name: "users",
		section: "People",
		class: Class::Referenced { own: "user_id IN (?1, ?2)" },
	},
];

/// Ids reserved for a replica in each AUTOINCREMENT table that syncs, at its pull.
const BLOCK: i64 = 100_000;

const NOW: &str = "CAST(unixepoch('subsec') * 1000000 AS INTEGER)";

/// A push waits for the outbox to be quiet this long…
const QUIET: jiff::SignedDuration = jiff::SignedDuration::from_secs(30);

/// …but no longer than this since its oldest row.
const AT_MOST: jiff::SignedDuration = jiff::SignedDuration::from_mins(5);
/// A section's tables, each with every row `down` holds for the subject.
pub type Section = BTreeMap<String, Vec<Vec<Value>>>;

type Query<'q> = sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments>;

/// A table of `panel.db`, and the word the UI calls what it holds.
pub struct Table {
	pub name: &'static str,
	pub section: &'static str,
	pub class: Class,
}

pub enum Class {
	/// The rows `down` holds come down; a row `up` holds, written locally, goes up whole, checked against its base.
	Owned { down: &'static str, up: &'static str },
	/// As [`Class::Owned`], inserts only.
	Appended { down: &'static str, up: &'static str },
	/// Every row down, none up: their curator's.
	Shared,
	/// The subject's rows down, read-only: a buy is held upstream.
	Money { down: &'static str },
	/// The rows `own` holds (`?2`: whoever acts in the subject's account, else the subject) and those any row the slice
	/// keeps references, down; none up: what the slice names, never the whole table.
	Referenced { own: &'static str },
	/// Nothing down, nothing up.
	Prod,
}

impl Class {
	/// Rows the slice keeps; `None`: every row.
	fn down(&self) -> Option<&'static str> {
		match self {
			Self::Owned { down, .. } | Self::Appended { down, .. } | Self::Money { down } => Some(down),
			Self::Shared | Self::Referenced { .. } => None,
			Self::Prod => Some("0"),
		}
	}
}

pub fn table(name: &str) -> Option<&'static Table> {
	TABLES.iter().find(|t| t.name == name)
}

/// A migration as each side tells the other: what it touches, by table.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ReplicaMigration")]
pub struct Migration {
	pub version: i64,
	/// Hex of sqlx's checksum of its SQL.
	pub checksum: String,
	/// Every table its SQL names.
	pub tables: BTreeSet<String>,
}

/// This build's migrations, each with the tables it names: its SQL's words (comments stripped) that are
/// tables any of them creates.
pub fn migrations() -> Vec<Migration> {
	let migrator = super::migrator();
	let ups: Vec<_> = migrator.iter().filter(|m| !m.migration_type.is_down_migration()).collect();
	let words = |sql: &str| -> Vec<String> {
		let mut code = String::new();
		let mut rest = sql;
		while !rest.is_empty() {
			if let Some(after) = rest.strip_prefix("--") {
				rest = after.find('\n').map_or("", |n| &after[n..]);
			} else if let Some(after) = rest.strip_prefix("/*") {
				rest = after.find("*/").map_or("", |n| &after[n + 2..]);
			} else {
				let c = rest.chars().next().expect("not empty");
				code.push(c);
				rest = &rest[c.len_utf8()..];
			}
		}
		code.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
			.filter(|w| !w.is_empty())
			.map(str::to_ascii_lowercase)
			.collect()
	};
	let created: BTreeSet<String> = ups
		.iter()
		.flat_map(|m| {
			let w = words(m.sql.as_str());
			let mut names = vec![];
			for (i, pair) in w.windows(2).enumerate() {
				match (pair[0].as_str(), pair[1].as_str()) {
					("create", "table") => {
						let at = if w.get(i + 2).is_some_and(|x| x == "if") { i + 5 } else { i + 2 };
						names.extend(w.get(at).cloned());
					}
					("rename", "to") => names.extend(w.get(i + 2).cloned()),
					_ => {}
				}
			}
			names
		})
		.collect();
	ups.iter()
		.map(|m| Migration {
			version: m.version,
			checksum: hex::encode(&*m.checksum),
			tables: words(m.sql.as_str()).into_iter().filter(|w| created.contains(w)).collect(),
		})
		.collect()
}

/// The subject's slice of the database `conn` is on, written to `to` (absent): a SQLite file at this database's
/// schema, holding of each table what its class keeps, nothing deleted left in its pages; each AUTOINCREMENT table
/// that syncs with a block of ids reserved here, which its sequence there allocates from.
pub async fn slice(conn: &mut SqliteConnection, subject: Uuid, actor: Option<Uuid>, to: &Path) -> eyre::Result<()> {
	let path = to.to_str().ok_or_else(|| eyre::eyre!("{} is not UTF-8", to.display()))?;
	let mut tx = super::begin_write(conn).await?;
	let counted: Vec<String> = sqlx::query_scalar("SELECT name FROM sqlite_schema WHERE type = 'table' AND sql LIKE '%AUTOINCREMENT%'")
		.fetch_all(&mut *tx)
		.await
		.wrap_err("the AUTOINCREMENT tables")?;
	let mut blocks = vec![];
	for name in counted.into_iter().filter(|n| table(n).and_then(synced).is_some()) {
		let seq: Option<i64> = sqlx::query_scalar("SELECT seq FROM sqlite_sequence WHERE name = ?1")
			.bind(&name)
			.fetch_optional(&mut *tx)
			.await
			.wrap_err("a sequence")?;
		let from = seq.unwrap_or(0); // no row: none ever inserted, which SQLite counts from 0
		match seq {
			Some(_) => sqlx::query("UPDATE sqlite_sequence SET seq = ?2 WHERE name = ?1"),
			None => sqlx::query("INSERT INTO sqlite_sequence (name, seq) VALUES (?1, ?2)"),
		}
		.bind(&name)
		.bind(from + BLOCK)
		.execute(&mut *tx)
		.await
		.wrap_err("reserving ids")?;
		blocks.push((name, from));
	}
	tx.commit().await.wrap_err("committing the reserved ids")?;
	sqlx::query("VACUUM INTO ?1").bind(path).execute(&mut *conn).await.wrap_err("copying the database")?;
	// No foreign key acts while slicing: a cascade would take what the subject's rows reference.
	let mut copy = SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(to).foreign_keys(false))
		.await
		.wrap_err("opening the copy")?;
	let names: Vec<String> = sqlx::query_scalar("SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
		.fetch_all(&mut copy)
		.await
		.wrap_err("listing the tables")?;
	let tables = names
		.iter()
		.map(|n| table(n).ok_or_else(|| eyre::eyre!("table {n} is in no class of the replica's registry")))
		.collect::<eyre::Result<Vec<_>>>()?;
	// The append-only tables' triggers refuse a DELETE: dropped while slicing, put back as they were.
	let triggers: Vec<(String, String)> = sqlx::query_as("SELECT name, sql FROM sqlite_schema WHERE type = 'trigger'")
		.fetch_all(&mut copy)
		.await
		.wrap_err("listing the triggers")?;
	let mut tx = copy.begin().await.wrap_err("slicing")?;
	for (name, _) in &triggers {
		sqlx::query(AssertSqlSafe(format!("DROP TRIGGER \"{name}\"")))
			.execute(&mut *tx)
			.await
			.wrap_err_with(|| format!("dropping {name}"))?;
	}
	let (named, cut): (Vec<_>, Vec<_>) = tables.into_iter().partition(|t| matches!(t.class, Class::Referenced { .. }));
	for t in cut.into_iter().chain(named) {
		let down = match t.class {
			Class::Referenced { own } => {
				let refs: Vec<(String, String, Option<String>)> = sqlx::query_as(
					"SELECT m.name, f.\"from\", f.\"to\" FROM sqlite_schema m JOIN pragma_foreign_key_list(m.name) f \
					 WHERE m.type = 'table' AND f.\"table\" = ?1",
				)
				.bind(t.name)
				.fetch_all(&mut *tx)
				.await
				.wrap_err_with(|| format!("what references {}", t.name))?;
				let Key::Columns(pk) = Shape::of(&mut tx, t.name).await?.key else {
					eyre::bail!("{} is referenced by its key", t.name)
				};
				let named: Vec<String> = refs
					.iter()
					.map(|(child, from, to)| format!("\"{}\" IN (SELECT \"{from}\" FROM \"{child}\")", to.as_deref().unwrap_or(&pk[0])))
					.collect();
				std::borrow::Cow::Owned(std::iter::once(own.to_owned()).chain(named).collect::<Vec<_>>().join(" OR "))
			}
			_ => match t.class.down() {
				Some(down) => std::borrow::Cow::Borrowed(down),
				None => continue,
			},
		};
		// IS NOT 1: a predicate NULL on a row deletes it too
		let delete = sqlx::query(AssertSqlSafe(format!("DELETE FROM \"{}\" WHERE ({down}) IS NOT 1", t.name))).bind(subject);
		match t.class {
			Class::Referenced { .. } => delete.bind(actor.unwrap_or(subject)),
			_ => delete,
		}
		.execute(&mut *tx)
		.await
		.wrap_err_with(|| format!("slicing {}", t.name))?;
	}
	for (name, sql) in &triggers {
		sqlx::query(AssertSqlSafe(sql.as_str()))
			.execute(&mut *tx)
			.await
			.wrap_err_with(|| format!("putting {name} back"))?;
	}
	for (name, from) in blocks {
		sqlx::query("UPDATE sqlite_sequence SET seq = ?2 WHERE name = ?1")
			.bind(&name)
			.bind(from)
			.execute(&mut *tx)
			.await
			.wrap_err("a block's start")?;
		sqlx::query("INSERT INTO replica_blocks (tbl, last) VALUES (?1, ?2)")
			.bind(&name)
			.bind(from + BLOCK)
			.execute(&mut *tx)
			.await
			.wrap_err("a block's end")?;
	}
	tx.commit().await.wrap_err("committing the slice")?;
	sqlx::query("VACUUM").execute(&mut copy).await.wrap_err("vacuuming the slice")?;
	copy.close().await.wrap_err("closing the slice")?;
	Ok(())
}

/// A column's value as SQLite holds it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ReplicaValue")]
#[serde(rename_all = "snake_case")]
pub enum Value {
	Null,
	Integer(i64),
	Real(f64),
	Text(String),
	/// Base64.
	Blob(
		#[serde(with = "base64_bytes")]
		#[schemars(with = "String")]
		Vec<u8>,
	),
}
impl Value {
	fn bind(self, q: Query<'_>) -> Query<'_> {
		match self {
			Self::Null => q.bind(None::<i64>),
			Self::Integer(i) => q.bind(i),
			Self::Real(r) => q.bind(r),
			Self::Text(t) => q.bind(t),
			Self::Blob(b) => q.bind(b),
		}
	}
}

mod base64_bytes {
	use base64::{Engine, engine::general_purpose::STANDARD};
	use serde::{Deserialize, Deserializer, Serializer};

	pub fn serialize<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
		s.serialize_str(&STANDARD.encode(bytes))
	}

	pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
		STANDARD.decode(String::deserialize(d)?).map_err(serde::de::Error::custom)
	}
}

/// A row's hash, both sides': its values in column order.
pub fn hash(values: &[Value]) -> eyre::Result<[u8; 32]> {
	use sha2::Digest;
	Ok(sha2::Sha256::digest(serde_json::to_vec(values).wrap_err("a row's values")?).into())
}

/// How a table's rows are named across both sides.
pub enum Key {
	/// Its primary key's columns, the same row's on each side: an id a replica allocates is in the block upstream
	/// reserved it.
	Columns(Vec<String>),
	/// None declared: its rows are only added, each under a rowid of the side it is on.
	Rowid,
}

/// A table's columns in order, and its key.
pub struct Shape {
	pub columns: Vec<String>,
	pub key: Key,
}
impl Shape {
	pub async fn of(conn: &mut SqliteConnection, tbl: &str) -> eyre::Result<Self> {
		let cols: Vec<(String, String, i64)> = sqlx::query_as("SELECT name, upper(type), pk FROM pragma_table_info(?1) ORDER BY cid")
			.bind(tbl)
			.fetch_all(&mut *conn)
			.await
			.wrap_err_with(|| format!("{tbl}'s columns"))?;
		eyre::ensure!(!cols.is_empty(), "no table {tbl}");
		let mut pk: Vec<_> = cols.iter().filter(|(_, _, pk)| *pk > 0).collect();
		pk.sort_by_key(|(_, _, n)| *n);
		let key = match pk.as_slice() {
			[] => Key::Rowid,
			cols => Key::Columns(cols.iter().map(|(name, _, _)| name.clone()).collect()),
		};
		Ok(Self {
			columns: cols.into_iter().map(|(name, _, _)| name).collect(),
			key,
		})
	}

	/// The key's columns as SQL, of `row` (`NEW`, `OLD`, or "" for the table's own).
	fn key_columns(&self, row: &str) -> Vec<String> {
		let dot = if row.is_empty() { String::new() } else { format!("{row}.") };
		match &self.key {
			Key::Columns(cols) => cols.iter().map(|c| format!("{dot}\"{c}\"")).collect(),
			Key::Rowid => vec![format!("{dot}rowid")],
		}
	}

	/// A row's key as `replica_base` and `upstream_outbox` name it: each key column's quote(), comma-joined.
	pub fn pk_sql(&self, row: &str) -> String {
		self.key_columns(row).iter().map(|c| format!("quote({c})")).collect::<Vec<_>>().join(" || ',' || ")
	}

	fn matches(&self) -> String {
		let cols = self.key_columns("");
		let marks: Vec<String> = (2..cols.len() + 2).map(|i| format!("?{i}")).collect();
		format!("({}) = ({})", cols.join(", "), marks.join(", "))
	}

	/// The row the key names, its values in column order.
	pub async fn row(&self, conn: &mut SqliteConnection, tbl: &str, key: &[Value]) -> eyre::Result<Option<Vec<Value>>> {
		let sql = format!("SELECT ?1, * FROM \"{tbl}\" WHERE {}", self.matches());
		let mut q = sqlx::query(AssertSqlSafe(sql)).bind(0_i64);
		for v in key {
			q = v.clone().bind(q);
		}
		let row = q.fetch_optional(&mut *conn).await.wrap_err_with(|| format!("a row of {tbl}"))?;
		row.map(|r| decode(&r, 1)).transpose()
	}

	/// The values of a key as `pk_sql` wrote it.
	pub async fn key_of(conn: &mut SqliteConnection, pk: &str) -> eyre::Result<Vec<Value>> {
		// pk is quote()'s output, so a list of SQL literals
		let row = sqlx::query(AssertSqlSafe(format!("SELECT {pk}")))
			.fetch_one(&mut *conn)
			.await
			.wrap_err_with(|| format!("the key {pk}"))?;
		decode(&row, 0)
	}

	/// Writes `values` as the row `key` names, inserted when absent (`Rowid`: always, under a rowid of this side's);
	/// its rowid.
	pub async fn put(&self, conn: &mut SqliteConnection, tbl: &str, key: &[Value], values: Vec<Value>) -> eyre::Result<i64> {
		eyre::ensure!(values.len() == self.columns.len(), "{tbl} has {} columns, not {}", self.columns.len(), values.len());
		let exists = matches!(self.key, Key::Columns(_)) && self.row(conn, tbl, key).await?.is_some();
		let (sql, values) = if exists {
			let set: Vec<String> = self.columns.iter().enumerate().map(|(i, c)| format!("\"{c}\" = ?{}", i + key.len() + 2)).collect();
			let sql = format!("UPDATE \"{tbl}\" SET {} WHERE {} RETURNING rowid", set.join(", "), self.matches());
			let mut all = vec![Value::Null];
			all.extend(key.iter().cloned());
			all.extend(values);
			(sql, all)
		} else {
			return self.insert(conn, tbl, values).await;
		};
		let mut q = sqlx::query(AssertSqlSafe(sql));
		for v in values {
			q = v.bind(q);
		}
		let row = q.fetch_one(&mut *conn).await.wrap_err_with(|| format!("writing a row of {tbl}"))?;
		Ok(sqlx::Row::try_get(&row, 0)?)
	}

	/// Inserts `values`; its rowid.
	async fn insert(&self, conn: &mut SqliteConnection, tbl: &str, values: Vec<Value>) -> eyre::Result<i64> {
		eyre::ensure!(values.len() == self.columns.len(), "{tbl} has {} columns, not {}", self.columns.len(), values.len());
		let marks: Vec<String> = (1..=self.columns.len()).map(|i| format!("?{i}")).collect();
		let names: Vec<String> = self.columns.iter().map(|c| format!("\"{c}\"")).collect();
		let mut q = sqlx::query(AssertSqlSafe(format!(
			"INSERT INTO \"{tbl}\" ({}) VALUES ({}) RETURNING rowid",
			names.join(", "),
			marks.join(", ")
		)));
		for v in values {
			q = v.bind(q);
		}
		let row = q.fetch_one(&mut *conn).await.wrap_err_with(|| format!("writing a row of {tbl}"))?;
		Ok(sqlx::Row::try_get(&row, 0)?)
	}

	//@codestyle::skip(swappable-args)
	/// Whether `up` holds of the row `key` names, for `subject`.
	async fn authority(&self, conn: &mut SqliteConnection, tbl: &str, up: &str, subject: Uuid, key: &[Value]) -> eyre::Result<bool> {
		let mut q = sqlx::query(AssertSqlSafe(format!("SELECT ({up}) IS 1 FROM \"{tbl}\" WHERE {}", self.matches()))).bind(subject);
		for v in key {
			q = v.clone().bind(q);
		}
		let row = q.fetch_optional(&mut *conn).await.wrap_err_with(|| format!("whose a row of {tbl} is"))?;
		Ok(row.map(|r| sqlx::Row::try_get(&r, 0)).transpose()?.unwrap_or(false)) // no row: none of theirs
	}

	pub async fn delete(&self, conn: &mut SqliteConnection, tbl: &str, key: &[Value]) -> eyre::Result<()> {
		let mut q = sqlx::query(AssertSqlSafe(format!("DELETE FROM \"{tbl}\" WHERE {}", self.matches()))).bind(0_i64);
		for v in key {
			q = v.clone().bind(q);
		}
		q.execute(&mut *conn).await.wrap_err_with(|| format!("deleting a row of {tbl}"))?;
		Ok(())
	}
}

/// The tables a migration of one side alone names, and a migration both have with other SQL: what does not sync.
pub fn unsynced(ours: &[Migration], theirs: &[Migration]) -> BTreeSet<String> {
	fn by_version(ms: &[Migration]) -> BTreeMap<i64, &Migration> {
		ms.iter().map(|m| (m.version, m)).collect()
	}
	let (ours, theirs) = (by_version(ours), by_version(theirs));
	let differ = |a: &BTreeMap<i64, &Migration>, b: &BTreeMap<i64, &Migration>| {
		a.iter()
			.filter(|(v, m)| b.get(v).is_none_or(|o| o.checksum != m.checksum))
			.flat_map(|(_, m)| m.tables.iter().cloned())
			.collect::<Vec<_>>()
	};
	differ(&ours, &theirs).into_iter().chain(differ(&theirs, &ours)).collect()
}

/// What upstream is, as it answers `GET /replica/head`.
#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ReplicaHead")]
pub struct Head {
	/// The commit it was built from; `None`: a build outside Nix.
	pub rev: Option<String>,
	pub migrations: Vec<Migration>,
	/// Each table's `CREATE TABLE` as its `sqlite_schema` holds it.
	pub schema: BTreeMap<String, String>,
}

/// Each table's SQL as `sqlite_schema` holds it.
pub async fn schema(conn: &mut SqliteConnection) -> eyre::Result<BTreeMap<String, String>> {
	let rows: Vec<(String, String)> = sqlx::query_as("SELECT name, sql FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
		.fetch_all(&mut *conn)
		.await
		.wrap_err("reading the schema")?;
	Ok(rows.into_iter().collect())
}

/// Opens this database as a replica of upstream's `head`: what does not sync written down, every table checked
/// against the registry and upstream's schema, the gate and capture triggers put in afresh.
pub async fn install(conn: &mut SqliteConnection, head: &Head) -> eyre::Result<BTreeSet<String>> {
	let unsynced = unsynced(&migrations(), &head.migrations);
	let ours = schema(conn).await?;
	for (name, sql) in &ours {
		eyre::ensure!(table(name).is_some() || unsynced.contains(name), "table {name} is in no class of the replica's registry");
		if let Some(theirs) = head.schema.get(name) {
			eyre::ensure!(
				theirs == sql || unsynced.contains(name),
				"{name}'s schema differs from upstream's, yet no migration of one side alone names it"
			);
		}
	}
	let mut tx = super::begin_write(conn).await?;
	sqlx::query("DELETE FROM replica_unsynced").execute(&mut *tx).await.wrap_err("forgetting what did not sync")?;
	for t in &unsynced {
		sqlx::query("INSERT INTO replica_unsynced (tbl) VALUES (?1)")
			.bind(t)
			.execute(&mut *tx)
			.await
			.wrap_err("noting what does not sync")?;
	}
	sqlx::query("INSERT INTO replica_upstream (id, head, seen_at) VALUES (1, ?1, ?2) ON CONFLICT (id) DO UPDATE SET head = excluded.head, seen_at = excluded.seen_at")
		.bind(serde_json::to_string(head).wrap_err("upstream's head")?)
		.bind(super::to_db(jiff::Timestamp::now()))
		.execute(&mut *tx)
		.await
		.wrap_err("noting upstream's head")?;
	let old: Vec<String> = sqlx::query_scalar("SELECT name FROM sqlite_schema WHERE type = 'trigger' AND name LIKE 'replica\\_%' ESCAPE '\\'")
		.fetch_all(&mut *tx)
		.await
		.wrap_err("listing the replica's triggers")?;
	for name in old {
		sqlx::query(AssertSqlSafe(format!("DROP TRIGGER \"{name}\"")))
			.execute(&mut *tx)
			.await
			.wrap_err_with(|| format!("dropping {name}"))?;
	}
	for t in TABLES.iter().filter(|t| ours.contains_key(t.name)) {
		let Some(updates) = synced(t) else { continue };
		eyre::ensure!(
			t.name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
			"table {} is named outside [a-z0-9_]",
			t.name
		);
		let shape = Shape::of(&mut tx, t.name).await?;
		let name = t.name;
		let unsynced = format!("EXISTS (SELECT 1 FROM replica_unsynced WHERE tbl = '{name}')");
		if ours[name].contains("AUTOINCREMENT") {
			let block = format!(
				"CREATE TRIGGER \"replica_block_{name}\" AFTER INSERT ON \"{name}\" \
				 WHEN NOT {unsynced} AND NEW.rowid > coalesce((SELECT last FROM replica_blocks WHERE tbl = '{name}'), 0) \
				 BEGIN SELECT RAISE(ABORT, 'replica: the ids upstream reserved for {name} are spent: pull the profile again'); END"
			);
			sqlx::query(AssertSqlSafe(block)).execute(&mut *tx).await.wrap_err_with(|| format!("bounding {name}'s ids"))?;
		}
		for op in ["INSERT", "UPDATE", "DELETE"] {
			let gate = format!(
				"CREATE TRIGGER \"replica_gate_{name}_{op}\" BEFORE {op} ON \"{name}\" \
				 WHEN {unsynced} AND NOT EXISTS (SELECT 1 FROM replica_accepted WHERE tbl = '{name}') \
				 BEGIN SELECT RAISE(ABORT, 'replica: {name} does not sync with upstream: accept that first'); END"
			);
			sqlx::query(AssertSqlSafe(gate)).execute(&mut *tx).await.wrap_err_with(|| format!("gating {name}"))?;
			if op != "INSERT" && !updates {
				continue;
			}
			let rows: &[&str] = match op {
				"INSERT" => &["NEW"],
				"UPDATE" => &["OLD", "NEW"],
				_ => &["OLD"],
			};
			let captures: String = rows
				.iter()
				.map(|row| {
					format!(
						"INSERT INTO upstream_outbox (tbl, pk, first_at, last_at, n) VALUES ('{name}', {}, {NOW}, {NOW}, 1) \
						 ON CONFLICT (tbl, pk) DO UPDATE SET last_at = excluded.last_at, n = n + 1;",
						shape.pk_sql(row)
					)
				})
				.collect();
			let capture = format!("CREATE TRIGGER \"replica_capture_{name}_{op}\" AFTER {op} ON \"{name}\" WHEN NOT {unsynced} BEGIN {captures} END");
			sqlx::query(AssertSqlSafe(capture)).execute(&mut *tx).await.wrap_err_with(|| format!("capturing {name}"))?;
		}
	}
	tx.commit().await.wrap_err("committing the replica's triggers")?;
	Ok(unsynced)
}

/// Every row of the tables that sync, as pulled: the base each is pushed against.
pub async fn base_all(conn: &mut SqliteConnection) -> eyre::Result<()> {
	let ours = schema(conn).await?;
	let mut tx = super::begin_write(conn).await?;
	sqlx::query("DELETE FROM replica_base").execute(&mut *tx).await.wrap_err("forgetting the bases")?;
	for t in TABLES.iter().filter(|t| synced(t).is_some() && ours.contains_key(t.name)) {
		let shape = Shape::of(&mut tx, t.name).await?;
		let rows = sqlx::query(AssertSqlSafe(format!("SELECT {} AS k, * FROM \"{}\"", shape.pk_sql(""), t.name)))
			.fetch_all(&mut *tx)
			.await
			.wrap_err_with(|| format!("{}'s rows", t.name))?;
		for row in rows {
			let pk: String = sqlx::Row::try_get(&row, 0)?;
			sqlx::query("INSERT INTO replica_base (tbl, pk, hash) VALUES (?1, ?2, ?3)")
				.bind(t.name)
				.bind(pk)
				.bind(hash(&decode(&row, 1)?)?.as_slice())
				.execute(&mut *tx)
				.await
				.wrap_err("keeping a base")?;
		}
	}
	tx.commit().await.wrap_err("committing the bases")?;
	Ok(())
}

/// A row a replica sends up.
#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ReplicaRow")]
pub struct Pushed {
	pub tbl: String,
	/// Its key's values; a `Rowid` table's row, its replica's own rowid.
	pub key: Vec<Value>,
	/// Hex of its hash as last agreed; `None`: the replica never had it from upstream.
	pub base: Option<String>,
	/// `None`: deleted.
	pub row: Option<Vec<Value>>,
}

/// What upstream made of a pushed row.
#[derive(Clone, Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ReplicaApplied")]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Applied {
	/// The row as upstream holds it now, under `key` (a `Rowid` table's row, upstream's own rowid); its hash in hex.
	Kept { key: Vec<Value>, hash: String },
	/// Not upstream's, as pushed.
	Gone,
	/// Upstream's row changed since the base: `theirs` its hash in hex, `None` gone.
	Conflict { theirs: Option<String> },
	/// Not the subject's to write, or its write refused.
	Refused { why: String },
	/// Not applied: another row of its push did not go, and a push goes whole or not at all.
	Waits,
}

/// Applies a replica's rows for `subject`, whole or not at all: rows written in one transaction there may rest on
/// each other (a version, the move onto it, the head moved), so one in conflict or refused holds every other.
pub async fn apply(conn: &mut SqliteConnection, subject: Uuid, rows: Vec<Pushed>) -> eyre::Result<Vec<Applied>> {
	let mut tx = super::begin_write(conn).await?;
	sqlx::query("PRAGMA defer_foreign_keys = ON").execute(&mut *tx).await.wrap_err("deferring foreign keys")?;
	let mut out = Vec::with_capacity(rows.len());
	for (i, p) in rows.into_iter().enumerate() {
		let tbl = p.tbl.clone();
		out.push(match apply_one(&mut tx, subject, p).await? {
			Ok(applied) => applied,
			Err(why) => {
				tracing::warn!(%subject, tbl, row = i, why, "a replica's row refused");
				Applied::Refused { why }
			}
		});
	}
	let whole = out.iter().all(|a| matches!(a, Applied::Kept { .. } | Applied::Gone));
	if !whole {
		tx.rollback().await.wrap_err("rolling a push back")?;
		return Ok(out
			.into_iter()
			.map(|a| if matches!(a, Applied::Kept { .. } | Applied::Gone) { Applied::Waits } else { a })
			.collect());
	}
	match tx.commit().await {
		Ok(()) => Ok(out),
		Err(e) => Ok(vec![Applied::Refused { why: format!("{e:#}") }; out.len()]), // a reference none of the push nor upstream holds
	}
}

/// A row waiting to go up.
pub struct Pending {
	pub tbl: String,
	pub pk: String,
	/// How many writes it has had: a flush drops it only if none came since.
	pub n: i64,
}

/// What waits to go up, oldest first, at most `limit`, of the tables that sync; nothing while a conflict is held,
/// since what waits may rest on it.
pub async fn pending(conn: &mut SqliteConnection, limit: i64) -> eyre::Result<Vec<Pending>> {
	let rows: Vec<(String, String, i64)> = sqlx::query_as(
		"SELECT tbl, pk, n FROM upstream_outbox WHERE tbl NOT IN (SELECT tbl FROM replica_unsynced) \
		 AND NOT EXISTS (SELECT 1 FROM upstream_outbox WHERE conflict_at IS NOT NULL) \
		 ORDER BY first_at, rowid LIMIT ?1",
	)
	.bind(limit)
	.fetch_all(&mut *conn)
	.await
	.wrap_err("reading the outbox")?;
	Ok(rows.into_iter().map(|(tbl, pk, n)| Pending { tbl, pk, n }).collect())
}

/// Whether to push now: a row only added waits for nothing; the rest wait until the outbox has been quiet
/// for a while, or its oldest has waited too long.
pub async fn due(conn: &mut SqliteConnection, now: jiff::Timestamp) -> eyre::Result<bool> {
	let appended: Vec<&str> = TABLES.iter().filter(|t| matches!(t.class, Class::Appended { .. })).map(|t| t.name).collect();
	let (count, oldest, latest, added): (i64, Option<i64>, Option<i64>, i64) = sqlx::query_as(
		"SELECT count(*), min(first_at), max(last_at), coalesce(sum(tbl IN (SELECT value FROM json_each(?1))), 0) FROM upstream_outbox \
		 WHERE tbl NOT IN (SELECT tbl FROM replica_unsynced) AND NOT EXISTS (SELECT 1 FROM upstream_outbox WHERE conflict_at IS NOT NULL)",
	)
	.bind(serde_json::to_string(&appended).wrap_err("the appended tables")?)
	.fetch_one(&mut *conn)
	.await
	.wrap_err("reading the outbox")?;
	Ok(match (oldest, latest) {
		(Some(oldest), Some(latest)) => {
			let (now, quiet, at_most) = (super::to_db(now), QUIET.as_micros() as i64, AT_MOST.as_micros() as i64);
			count > 0 && (added > 0 || now - latest >= quiet || now - oldest >= at_most)
		}
		_ => false,
	})
}

/// `pending` as pushed: each row as it is now, against its base.
pub async fn pushed(conn: &mut SqliteConnection, pending: &[Pending]) -> eyre::Result<Vec<Pushed>> {
	let mut out = Vec::with_capacity(pending.len());
	for p in pending {
		let shape = Shape::of(conn, &p.tbl).await?;
		let key = Shape::key_of(conn, &p.pk).await?;
		let row = shape.row(conn, &p.tbl, &key).await?;
		let base: Option<Vec<u8>> = sqlx::query_scalar("SELECT hash FROM replica_base WHERE tbl = ?1 AND pk = ?2")
			.bind(&p.tbl)
			.bind(&p.pk)
			.fetch_optional(&mut *conn)
			.await
			.wrap_err("reading a base")?;
		out.push(Pushed {
			tbl: p.tbl.clone(),
			key,
			base: base.map(hex::encode),
			row,
		});
	}
	Ok(out)
}

/// Upstream's answers to `pending`, kept: a row upstream holds becomes its base; a conflict or a refusal is held
/// until the person resolves it.
pub async fn settle(conn: &mut SqliteConnection, pending: &[Pending], answers: Vec<Applied>) -> eyre::Result<()> {
	eyre::ensure!(pending.len() == answers.len(), "upstream answered {} of {} rows", answers.len(), pending.len());
	let now = super::to_db(jiff::Timestamp::now());
	let mut tx = super::begin_write(conn).await?;
	for (p, a) in pending.iter().zip(answers) {
		let drop = sqlx::query("DELETE FROM upstream_outbox WHERE tbl = ?1 AND pk = ?2 AND n = ?3");
		match a {
			Applied::Kept { key, hash } => {
				if let Key::Rowid = Shape::of(&mut tx, &p.tbl).await?.key {
					// added only, under a rowid of each side's own: nothing to base
					drop.bind(&p.tbl).bind(&p.pk).bind(p.n).execute(&mut *tx).await.wrap_err("dropping a row sent")?;
					continue;
				}
				eyre::ensure!(key == Shape::key_of(&mut tx, &p.pk).await?, "upstream answered {}'s row {} under another key", p.tbl, p.pk);
				sqlx::query("INSERT INTO replica_base (tbl, pk, hash) VALUES (?1, ?2, ?3) ON CONFLICT (tbl, pk) DO UPDATE SET hash = excluded.hash")
					.bind(&p.tbl)
					.bind(&p.pk)
					.bind(hex::decode(&hash).wrap_err("upstream's hash")?)
					.execute(&mut *tx)
					.await
					.wrap_err("keeping a base")?;
				drop.bind(&p.tbl).bind(&p.pk).bind(p.n).execute(&mut *tx).await.wrap_err("dropping a row sent")?;
			}
			Applied::Gone => {
				sqlx::query("DELETE FROM replica_base WHERE tbl = ?1 AND pk = ?2")
					.bind(&p.tbl)
					.bind(&p.pk)
					.execute(&mut *tx)
					.await
					.wrap_err("forgetting a base")?;
				drop.bind(&p.tbl).bind(&p.pk).bind(p.n).execute(&mut *tx).await.wrap_err("dropping a row sent")?;
			}
			Applied::Conflict { theirs } => {
				let theirs = theirs.map(hex::decode).transpose().wrap_err("upstream's hash")?;
				sqlx::query("UPDATE upstream_outbox SET conflict_at = ?3, theirs = ?4, why = NULL WHERE tbl = ?1 AND pk = ?2")
					.bind(&p.tbl)
					.bind(&p.pk)
					.bind(now)
					.bind(theirs)
					.execute(&mut *tx)
					.await
					.wrap_err("holding a conflict")?;
			}
			Applied::Waits => {}
			Applied::Refused { why } => {
				sqlx::query("UPDATE upstream_outbox SET conflict_at = ?3, theirs = NULL, why = ?4 WHERE tbl = ?1 AND pk = ?2")
					.bind(&p.tbl)
					.bind(&p.pk)
					.bind(now)
					.bind(why)
					.execute(&mut *tx)
					.await
					.wrap_err("holding a refusal")?;
			}
		}
	}
	tx.commit().await.wrap_err("committing upstream's answers")?;
	Ok(())
}

/// How a person resolves a row upstream did not take.
pub enum Resolution {
	/// Theirs becomes the base: the row goes up again as it is here.
	Keep,
	/// Upstream's rows of the row's section, as it answered them, replace this side's: what was written here of it
	/// and not taken is dropped.
	Take(Section),
}

/// The tables that sync in `tbl`'s section.
pub fn section_of(tbl: &str) -> Vec<&'static str> {
	let Some(t) = table(tbl) else { return vec![] };
	TABLES.iter().filter(|o| o.section == t.section && synced(o).is_some()).map(|o| o.name).collect()
}

/// Every row `down` holds for `subject` in `tbl`'s section; `None`: no table that syncs.
pub async fn section(conn: &mut SqliteConnection, subject: Uuid, tbl: &str) -> eyre::Result<Option<Section>> {
	let tables = section_of(tbl);
	if tables.is_empty() {
		return Ok(None);
	}
	let mut out = Section::new();
	for name in tables {
		let down = table(name).and_then(|t| t.class.down()).expect("a table that syncs comes down");
		let rows = sqlx::query(AssertSqlSafe(format!("SELECT ?1, * FROM \"{name}\" WHERE ({down}) IS 1")))
			.bind(subject)
			.fetch_all(&mut *conn)
			.await
			.wrap_err_with(|| format!("{name}'s rows"))?;
		out.insert(name.to_owned(), rows.iter().map(|r| decode(r, 1)).collect::<eyre::Result<_>>()?);
	}
	Ok(Some(out))
}

//@codestyle::skip(swappable-args)
pub async fn resolve(conn: &mut SqliteConnection, tbl: &str, pk: &str, how: Resolution) -> eyre::Result<bool> {
	let mut tx = super::begin_write(conn).await?;
	let held: Option<Option<Vec<u8>>> = sqlx::query_scalar("SELECT theirs FROM upstream_outbox WHERE tbl = ?1 AND pk = ?2 AND conflict_at IS NOT NULL")
		.bind(tbl)
		.bind(pk)
		.fetch_optional(&mut *tx)
		.await
		.wrap_err("reading a conflict")?;
	let Some(theirs) = held else { return Ok(false) };
	let base = match how {
		Resolution::Keep => {
			sqlx::query("UPDATE upstream_outbox SET conflict_at = NULL, theirs = NULL, why = NULL WHERE tbl = ?1 AND pk = ?2")
				.bind(tbl)
				.bind(pk)
				.execute(&mut *tx)
				.await
				.wrap_err("releasing a conflict")?;
			theirs
		}
		Resolution::Take(section) => {
			// the section as upstream holds it: its own triggers (append-only histories among them) stand aside while
			// this side's copy of it is replaced, and are put back as they were
			let names: Vec<&String> = section.keys().collect();
			let triggers: Vec<(String, String)> = sqlx::query_as("SELECT name, sql FROM sqlite_schema WHERE type = 'trigger' AND tbl_name IN (SELECT value FROM json_each(?1))")
				.bind(serde_json::to_string(&names)?)
				.fetch_all(&mut *tx)
				.await
				.wrap_err("the section's triggers")?;
			sqlx::query("PRAGMA defer_foreign_keys = ON").execute(&mut *tx).await.wrap_err("deferring foreign keys")?;
			for (name, _) in &triggers {
				sqlx::query(AssertSqlSafe(format!("DROP TRIGGER \"{name}\"")))
					.execute(&mut *tx)
					.await
					.wrap_err_with(|| format!("dropping {name}"))?;
			}
			for (t, rows) in section {
				let shape = Shape::of(&mut tx, &t).await?;
				sqlx::query(AssertSqlSafe(format!("DELETE FROM \"{t}\"")))
					.execute(&mut *tx)
					.await
					.wrap_err_with(|| format!("emptying {t}"))?;
				sqlx::query("DELETE FROM replica_base WHERE tbl = ?1")
					.bind(&t)
					.execute(&mut *tx)
					.await
					.wrap_err("forgetting a table's bases")?;
				sqlx::query("DELETE FROM upstream_outbox WHERE tbl = ?1")
					.bind(&t)
					.execute(&mut *tx)
					.await
					.wrap_err("dropping a table's outbox")?;
				for values in rows {
					let h = hash(&values)?;
					let rowid = shape.insert(&mut tx, &t, values).await?;
					let pk: String = sqlx::query_scalar(AssertSqlSafe(format!("SELECT {} FROM \"{t}\" WHERE rowid = ?1", shape.pk_sql(""))))
						.bind(rowid)
						.fetch_one(&mut *tx)
						.await
						.wrap_err("a row's key")?;
					sqlx::query("INSERT INTO replica_base (tbl, pk, hash) VALUES (?1, ?2, ?3)")
						.bind(&t)
						.bind(pk)
						.bind(h.as_slice())
						.execute(&mut *tx)
						.await
						.wrap_err("keeping a base")?;
				}
			}
			for (name, sql) in &triggers {
				sqlx::query(AssertSqlSafe(sql.as_str()))
					.execute(&mut *tx)
					.await
					.wrap_err_with(|| format!("putting {name} back"))?;
			}
			tx.commit().await.wrap_err("committing a section taken")?;
			return Ok(true);
		}
	};
	match base {
		Some(h) => sqlx::query("INSERT INTO replica_base (tbl, pk, hash) VALUES (?1, ?2, ?3) ON CONFLICT (tbl, pk) DO UPDATE SET hash = excluded.hash")
			.bind(tbl)
			.bind(pk)
			.bind(h),
		None => sqlx::query("DELETE FROM replica_base WHERE tbl = ?1 AND pk = ?2").bind(tbl).bind(pk),
	}
	.execute(&mut *tx)
	.await
	.wrap_err("keeping a base")?;
	tx.commit().await.wrap_err("committing a resolution")?;
	Ok(true)
}

fn decode(row: &sqlx::sqlite::SqliteRow, from: usize) -> eyre::Result<Vec<Value>> {
	use sqlx::{Row, TypeInfo, ValueRef};
	(from..row.len())
		.map(|i| {
			let raw = row.try_get_raw(i)?;
			if raw.is_null() {
				return Ok(Value::Null);
			}
			Ok(match raw.type_info().name() {
				"INTEGER" => Value::Integer(row.try_get(i)?),
				"REAL" => Value::Real(row.try_get(i)?),
				"TEXT" => Value::Text(row.try_get(i)?),
				"BLOB" => Value::Blob(row.try_get(i)?),
				other => eyre::bail!("a value of storage class {other}"),
			})
		})
		.collect()
}

fn synced(t: &Table) -> Option<bool> {
	match t.class {
		Class::Owned { .. } => Some(true),
		Class::Appended { .. } => Some(false),
		Class::Shared | Class::Money { .. } | Class::Referenced { .. } | Class::Prod => None,
	}
}

async fn apply_one(conn: &mut SqliteConnection, subject: Uuid, p: Pushed) -> eyre::Result<Result<Applied, String>> {
	let Some(t) = table(&p.tbl) else { return Ok(Err(format!("no table {}", p.tbl))) };
	let (up, appended) = match t.class {
		Class::Owned { up, .. } => (up, false),
		Class::Appended { up, .. } => (up, true),
		_ => return Ok(Err(format!("{} does not sync", t.name))),
	};
	let shape = Shape::of(conn, t.name).await?;
	if let Some(values) = &p.row
		&& values.len() != shape.columns.len()
	{
		return Ok(Err(format!("{} has {} columns here, not {}", t.name, shape.columns.len(), values.len())));
	}
	let hex_of = |values: &[Value]| hash(values).map(hex::encode);
	let written = async |conn: &mut SqliteConnection, key: Vec<Value>| -> eyre::Result<Result<Applied, String>> {
		if !shape.authority(conn, t.name, up, subject, &key).await? {
			return Ok(Err(format!("not the subject's to write in {}", t.name)));
		}
		let now = shape.row(conn, t.name, &key).await?.ok_or_else(|| eyre::eyre!("a row just written"))?;
		Ok(Ok(Applied::Kept { hash: hex_of(&now)?, key }))
	};
	if let Key::Rowid = shape.key {
		let Some(values) = p.row else { return Ok(Err(format!("{} rows are only added", t.name))) };
		return match shape.put(conn, t.name, &p.key, values).await {
			Ok(rowid) => written(conn, vec![Value::Integer(rowid)]).await,
			Err(e) => Ok(Err(format!("{e:#}"))),
		};
	}
	let current = shape.row(conn, t.name, &p.key).await?;
	let theirs = current.as_deref().map(hex_of).transpose()?;
	let ours = p.row.as_deref().map(hex_of).transpose()?;
	if p.row.is_none() && (p.base.is_none() || theirs.is_none()) {
		return Ok(Ok(Applied::Gone)); // never had it, or both deleted it
	}
	if p.base.is_none() && theirs.is_some() && theirs == ours {
		return Ok(Ok(Applied::Kept {
			key: p.key,
			hash: ours.expect("compared"),
		}));
	}
	if p.base != theirs {
		return Ok(Ok(Applied::Conflict { theirs }));
	}
	if appended && current.is_some() {
		return Ok(Err(format!("{} rows are only added", t.name)));
	}
	if current.is_some() && !shape.authority(conn, t.name, up, subject, &p.key).await? {
		return Ok(Err(format!("not the subject's to write in {}", t.name)));
	}
	let Some(values) = p.row else {
		return Ok(match shape.delete(conn, t.name, &p.key).await {
			Ok(()) => Ok(Applied::Gone),
			Err(e) => Err(format!("{e:#}")),
		});
	};
	match shape.put(conn, t.name, &p.key, values).await {
		Ok(_) => written(conn, p.key).await,
		Err(e) => Ok(Err(format!("{e:#}"))),
	}
}
