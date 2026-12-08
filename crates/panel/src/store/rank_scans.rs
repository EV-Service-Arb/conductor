//! Rank scans and their cells (`migrations/…_rank_scans.up.sql`).

use eyre::WrapErr;
use gmaps_scan_core::scan::{Answer, Setup};
use jiff::Timestamp;
use sqlx::SqliteConnection;
use uuid::Uuid;

use super::{from_db, to_db};
use crate::scans::{Cell, Scan, State};

const SCAN: &str = "SELECT id, gmb_id, by, setup, started_at, ended_at, state, why, searches, rivals, spent, \
	(SELECT count(*) FROM rank_scan_cells c WHERE c.scan = s.id) FROM rank_scans s";

type ScanRow = (i64, i64, Uuid, String, i64, Option<i64>, String, Option<String>, i64, i64, i64, i64);
type CellRow = (i64, i64, Option<String>, Option<i64>, Option<String>);

pub(crate) async fn insert(conn: &mut SqliteConnection, gmb_id: i64, by: Uuid, setup: &Setup, now: Timestamp) -> eyre::Result<i64> {
	sqlx::query_scalar("INSERT INTO rank_scans (gmb_id, by, setup, setup_id, started_at, state, searches, rivals, spent) VALUES ($1, $2, $3, $4, $5, 'queued', 0, 0, 0) RETURNING id")
		.bind(gmb_id)
		.bind(by)
		.bind(serde_json::to_string(setup)?)
		.bind(setup.id())
		.bind(to_db(now))
		.fetch_one(&mut *conn)
		.await
		.wrap_err("writing a rank scan")
}

pub(crate) async fn scan(conn: &mut SqliteConnection, id: i64) -> eyre::Result<Option<Scan>> {
	let row: Option<ScanRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SCAN} WHERE s.id = $1")))
		.bind(id)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("loading a rank scan")?;
	row.map(scan_of).transpose()
}

/// GBP `gmb_id`'s, newest first.
pub(crate) async fn of_gmb(conn: &mut SqliteConnection, gmb_id: i64) -> eyre::Result<Vec<Scan>> {
	let rows: Vec<ScanRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SCAN} WHERE s.gmb_id = $1 ORDER BY s.started_at DESC, s.id DESC")))
		.bind(gmb_id)
		.fetch_all(&mut *conn)
		.await
		.wrap_err("listing a GBP's rank scans")?;
	rows.into_iter().map(scan_of).collect()
}

/// Queued or running, `by`'s alone when named, oldest first.
pub(crate) async fn unended(conn: &mut SqliteConnection, by: Option<Uuid>) -> eyre::Result<Vec<Scan>> {
	let rows: Vec<ScanRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
		"{SCAN} WHERE s.state IN ('queued', 'running') AND ($1 IS NULL OR s.by = $1) ORDER BY s.started_at, s.id"
	)))
	.bind(by)
	.fetch_all(&mut *conn)
	.await
	.wrap_err("listing the rank scans under way")?;
	rows.into_iter().map(scan_of).collect()
}

pub(crate) async fn cells(conn: &mut SqliteConnection, scan: i64) -> eyre::Result<Vec<Cell>> {
	let rows: Vec<CellRow> = sqlx::query_as("SELECT term, point, ids, fetched_at, refused FROM rank_scan_cells WHERE scan = $1 ORDER BY term, point")
		.bind(scan)
		.fetch_all(&mut *conn)
		.await
		.wrap_err("loading a rank scan's cells")?;
	rows.into_iter()
		.map(|(term, point, ids, fetched_at, refused)| {
			let answer = match (ids, fetched_at, refused) {
				(Some(ids), Some(at), None) => Ok(Answer {
					ids: serde_json::from_str(&ids).wrap_err("a cell's ids")?,
					fetched_s: u64::try_from(from_db(at)?.as_second()).wrap_err("fetched before 1970")?,
				}),
				(None, None, Some(why)) => Err(why),
				row => eyre::bail!("a cell of scan {scan} is {row:?}, which the table's checks refuse"),
			};
			Ok(Cell {
				term: usize::try_from(term)?,
				point: usize::try_from(point)?,
				answer,
			})
		})
		.collect()
}

/// A cell answered, over a refusal it held.
pub(crate) async fn answered(conn: &mut SqliteConnection, scan: i64, term: usize, point: usize, answer: &Answer) -> eyre::Result<()> {
	let at = Timestamp::from_second(i64::try_from(answer.fetched_s)?)?;
	sqlx::query("INSERT OR REPLACE INTO rank_scan_cells (scan, term, point, ids, fetched_at, refused) VALUES ($1, $2, $3, $4, $5, NULL)")
		.bind(scan)
		.bind(i64::try_from(term)?)
		.bind(i64::try_from(point)?)
		.bind(serde_json::to_string(&answer.ids)?)
		.bind(to_db(at))
		.execute(&mut *conn)
		.await
		.wrap_err("writing a rank scan's cell")?;
	Ok(())
}

pub(crate) async fn refused(conn: &mut SqliteConnection, scan: i64, term: usize, point: usize, why: &str) -> eyre::Result<()> {
	sqlx::query("INSERT OR REPLACE INTO rank_scan_cells (scan, term, point, ids, fetched_at, refused) VALUES ($1, $2, $3, NULL, NULL, $4)")
		.bind(scan)
		.bind(i64::try_from(term)?)
		.bind(i64::try_from(point)?)
		.bind(why)
		.execute(&mut *conn)
		.await
		.wrap_err("writing a rank scan's refused cell")?;
	Ok(())
}

/// The refusals of scan `scan` forgotten: a resume asks them again.
pub(crate) async fn unrefuse(conn: &mut SqliteConnection, scan: i64) -> eyre::Result<()> {
	sqlx::query("DELETE FROM rank_scan_cells WHERE scan = $1 AND refused IS NOT NULL")
		.bind(scan)
		.execute(&mut *conn)
		.await
		.wrap_err("forgetting a rank scan's refusals")?;
	Ok(())
}

pub(crate) async fn bought(conn: &mut SqliteConnection, scan: i64, searches: i64, rivals: i64, spent: i64) -> eyre::Result<()> {
	sqlx::query("UPDATE rank_scans SET searches = $2, rivals = $3, spent = $4 WHERE id = $1")
		.bind(scan)
		.bind(searches)
		.bind(rivals)
		.bind(spent)
		.execute(&mut *conn)
		.await
		.wrap_err("counting a rank scan's buys")?;
	Ok(())
}

/// `state`, ended at `at` when it is an end.
pub(crate) async fn set_state(conn: &mut SqliteConnection, scan: i64, state: State, why: Option<&str>, at: Option<Timestamp>) -> eyre::Result<()> {
	sqlx::query("UPDATE rank_scans SET state = $2, why = $3, ended_at = $4 WHERE id = $1")
		.bind(scan)
		.bind(<&str>::from(state))
		.bind(why)
		.bind(at.map(to_db))
		.execute(&mut *conn)
		.await
		.wrap_err("moving a rank scan")?;
	Ok(())
}

fn scan_of((id, gmb_id, by, setup, started_at, ended_at, state, why, searches, rivals, spent, cells): ScanRow) -> eyre::Result<Scan> {
	Ok(Scan {
		id,
		gmb_id,
		by,
		setup: serde_json::from_str(&setup).wrap_err_with(|| format!("rank scan {id}'s setup"))?,
		started_at: from_db(started_at)?,
		ended_at: ended_at.map(from_db).transpose()?,
		state: state.parse().wrap_err_with(|| format!("rank scan {id}'s state {state:?}"))?,
		why,
		searches,
		rivals,
		spent,
		cells: usize::try_from(cells)?,
	})
}
