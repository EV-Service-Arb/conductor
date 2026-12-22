//! Rank scans and their cells (`migrations/…_rank_scans.up.sql`).

use eyre::WrapErr;
use gmaps_scan_core::{
	Via,
	scan::{Answer, Setup},
};
use jiff::Timestamp;
use sa_wire::prices::{Start, Wallet};
use sqlx::SqliteConnection;
use uuid::Uuid;

use super::{from_db, to_db};
use crate::scans::{Batch, Cell, Scan, Schedule, State};

const SCAN: &str = "SELECT id, gmb_id, by, setup, via, started_at, ended_at, state, why, searches, rivals, spent, \
	(SELECT count(*) FROM rank_scan_cells c WHERE c.scan = s.id), schedule, dropped, batch FROM rank_scans s";
const BATCH: &str = "SELECT id, by, kind, title, trade, country, created_at, cut FROM rank_scan_batches";
const SCHEDULE: &str = "SELECT id, gmb_id, by, setup, via, every_days, drop_by, created_at, next_at, stopped_at, why FROM rank_scan_schedules";

type ScanRow = (
	i64,
	Option<i64>,
	Uuid,
	String,
	Option<String>,
	i64,
	Option<i64>,
	String,
	Option<String>,
	i64,
	i64,
	i64,
	i64,
	Option<i64>,
	Option<f64>,
	Option<i64>,
);
type BatchRow = (i64, Uuid, String, String, Option<String>, Option<String>, i64, String);
type ScheduleRow = (i64, i64, Uuid, String, Option<String>, i64, Option<f64>, i64, i64, Option<i64>, Option<String>);
type CellRow = (i64, i64, Option<String>, Option<i64>, Option<String>, Option<String>);

/// Of a GBP (`gmb_id`), or of an area in `batch`; a run of `schedule`, or of `batch`.
#[expect(clippy::too_many_arguments, reason = "each is the scan's")]
pub(crate) async fn insert(
	conn: &mut SqliteConnection,
	gmb_id: Option<i64>,
	by: Wallet,
	setup: &Setup,
	via: Option<Via>,
	schedule: Option<i64>,
	batch: Option<i64>,
	now: Timestamp,
) -> eyre::Result<i64> {
	sqlx::query_scalar(
		"INSERT INTO rank_scans (gmb_id, by, setup, setup_id, via, started_at, state, searches, rivals, spent, schedule, batch, by_person) VALUES ($1, $2, $3, $4, $5, $6, 'queued', 0, 0, 0, $7, $8, $9) RETURNING id",
	)
	.bind(gmb_id)
	.bind(by.user)
	.bind(serde_json::to_string(setup)?)
	.bind(setup.id())
	.bind(via.map(<&str>::from))
	.bind(to_db(now))
	.bind(schedule)
	.bind(batch)
	.bind(by.start == Start::Person)
	.fetch_one(&mut *conn)
	.await
	.wrap_err("writing a rank scan")
}

/// Who started scan `id`.
pub(crate) async fn started(conn: &mut SqliteConnection, id: i64) -> eyre::Result<Start> {
	let by_person: bool = sqlx::query_scalar("SELECT by_person FROM rank_scans WHERE id = $1")
		.bind(id)
		.fetch_one(&mut *conn)
		.await
		.wrap_err("reading who started a rank scan")?;
	Ok(if by_person { Start::Person } else { Start::Automation })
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
	let rows: Vec<CellRow> = sqlx::query_as("SELECT term, point, ids, fetched_at, refused, cited FROM rank_scan_cells WHERE scan = $1 ORDER BY term, point")
		.bind(scan)
		.fetch_all(&mut *conn)
		.await
		.wrap_err("loading a rank scan's cells")?;
	rows.into_iter()
		.map(|(term, point, ids, fetched_at, refused, cited)| {
			let answer = match (ids, fetched_at, refused, cited) {
				(Some(ids), Some(at), None, cited) => Ok(Answer {
					ids: serde_json::from_str(&ids).wrap_err("a cell's ids")?,
					fetched_s: u64::try_from(from_db(at)?.as_second()).wrap_err("fetched before 1970")?,
					cited: cited.map(|c| serde_json::from_str(&c)).transpose().wrap_err("a cell's citations")?.unwrap_or_default(), // NULL: it cites nothing
				}),
				(None, None, Some(why), None) => Err(why),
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

/// The actions kept of a scan: their JSON, and when written.
pub(crate) async fn actions(conn: &mut SqliteConnection, scan: i64) -> eyre::Result<Option<(String, Timestamp)>> {
	let row: Option<(String, i64)> = sqlx::query_as("SELECT body, written_at FROM rank_scan_actions WHERE scan = $1")
		.bind(scan)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("loading a rank scan's actions")?;
	row.map(|(body, at)| Ok((body, from_db(at)?))).transpose()
}

pub(crate) async fn keep_actions(conn: &mut SqliteConnection, scan: i64, body: &str, at: Timestamp) -> eyre::Result<()> {
	sqlx::query(
		"INSERT INTO rank_scan_actions (scan, body, written_at) VALUES ($1, $2, $3) \
		 ON CONFLICT (scan) DO UPDATE SET body = excluded.body, written_at = excluded.written_at",
	)
	.bind(scan)
	.bind(body)
	.bind(to_db(at))
	.execute(&mut *conn)
	.await
	.wrap_err("keeping a rank scan's actions")?;
	Ok(())
}

/// A cell answered, over a refusal it held.
//@codestyle::skip(swappable-args)
pub(crate) async fn answered(conn: &mut SqliteConnection, scan: i64, term: usize, point: usize, answer: &Answer) -> eyre::Result<()> {
	let at = Timestamp::from_second(i64::try_from(answer.fetched_s)?)?;
	sqlx::query("INSERT OR REPLACE INTO rank_scan_cells (scan, term, point, ids, fetched_at, refused, cited) VALUES ($1, $2, $3, $4, $5, NULL, $6)")
		.bind(scan)
		.bind(i64::try_from(term)?)
		.bind(i64::try_from(point)?)
		.bind(serde_json::to_string(&answer.ids)?)
		.bind(to_db(at))
		.bind((!answer.cited.is_empty()).then(|| serde_json::to_string(&answer.cited)).transpose()?)
		.execute(&mut *conn)
		.await
		.wrap_err("writing a rank scan's cell")?;
	Ok(())
}

//@codestyle::skip(swappable-args)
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

//@codestyle::skip(swappable-args)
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

/// Schedule `schedule`'s run that ended last before `scan` began, done or partial.
//@codestyle::skip(swappable-args)
pub(crate) async fn run_before(conn: &mut SqliteConnection, schedule: i64, scan: i64) -> eyre::Result<Option<Scan>> {
	let row: Option<ScanRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
		"{SCAN} WHERE s.schedule = $1 AND s.id < $2 AND s.state IN ('done', 'partial') ORDER BY s.started_at DESC, s.id DESC LIMIT 1"
	)))
	.bind(schedule)
	.bind(scan)
	.fetch_optional(&mut *conn)
	.await
	.wrap_err("loading a schedule's run before")?;
	row.map(scan_of).transpose()
}

pub(crate) async fn set_dropped(conn: &mut SqliteConnection, scan: i64, by: f64) -> eyre::Result<()> {
	sqlx::query("UPDATE rank_scans SET dropped = $2 WHERE id = $1")
		.bind(scan)
		.bind(by)
		.execute(&mut *conn)
		.await
		.wrap_err("marking a rank scan's drop")?;
	Ok(())
}

/// Of `owner`'s GBPs, each whose latest scheduled run to end dropped: that run.
pub(crate) async fn drops(conn: &mut SqliteConnection, owner: Uuid) -> eyre::Result<Vec<Scan>> {
	let rows: Vec<ScanRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
		"{SCAN} WHERE s.gmb_id IN (SELECT g.id FROM gmbs g WHERE g.owner = $1) AND s.dropped IS NOT NULL AND s.id = (SELECT l.id FROM rank_scans l \
		 WHERE l.gmb_id = s.gmb_id AND l.schedule IS NOT NULL AND l.state IN ('done', 'partial') ORDER BY l.started_at DESC, l.id DESC LIMIT 1)"
	)))
	.bind(owner)
	.fetch_all(&mut *conn)
	.await
	.wrap_err("listing the rank drops")?;
	rows.into_iter().map(scan_of).collect()
}

pub(crate) async fn insert_schedule(conn: &mut SqliteConnection, s: &Schedule) -> eyre::Result<i64> {
	sqlx::query_scalar(
		"INSERT INTO rank_scan_schedules (gmb_id, by, setup, setup_id, via, every_days, drop_by, created_at, next_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
	)
	.bind(s.gmb_id)
	.bind(s.by)
	.bind(serde_json::to_string(&s.setup)?)
	.bind(s.setup.id())
	.bind(s.via.map(<&str>::from))
	.bind(i64::from(s.every_days))
	.bind(s.drop_by)
	.bind(to_db(s.created_at))
	.bind(to_db(s.next_at))
	.fetch_one(&mut *conn)
	.await
	.wrap_err("writing a rank scan schedule")
}

pub(crate) async fn schedule(conn: &mut SqliteConnection, id: i64) -> eyre::Result<Option<Schedule>> {
	let row: Option<ScheduleRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SCHEDULE} WHERE id = $1")))
		.bind(id)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("loading a rank scan schedule")?;
	row.map(schedule_of).transpose()
}

/// GBP `gmb_id`'s, newest first, stopped ones too.
pub(crate) async fn schedules_of(conn: &mut SqliteConnection, gmb_id: i64) -> eyre::Result<Vec<Schedule>> {
	let rows: Vec<ScheduleRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SCHEDULE} WHERE gmb_id = $1 ORDER BY created_at DESC, id DESC")))
		.bind(gmb_id)
		.fetch_all(&mut *conn)
		.await
		.wrap_err("listing a GBP's rank scan schedules")?;
	rows.into_iter().map(schedule_of).collect()
}

/// Running, and due by `now`.
pub(crate) async fn schedules_due(conn: &mut SqliteConnection, now: Timestamp) -> eyre::Result<Vec<Schedule>> {
	let rows: Vec<ScheduleRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SCHEDULE} WHERE stopped_at IS NULL AND next_at <= $1 ORDER BY next_at, id")))
		.bind(to_db(now))
		.fetch_all(&mut *conn)
		.await
		.wrap_err("listing the rank scan schedules due")?;
	rows.into_iter().map(schedule_of).collect()
}

/// When the next running schedule is due.
pub(crate) async fn next_due(conn: &mut SqliteConnection) -> eyre::Result<Option<Timestamp>> {
	let at: Option<i64> = sqlx::query_scalar("SELECT min(next_at) FROM rank_scan_schedules WHERE stopped_at IS NULL")
		.fetch_one(&mut *conn)
		.await
		.wrap_err("the next rank scan schedule due")?;
	at.map(from_db).transpose()
}

pub(crate) async fn set_next(conn: &mut SqliteConnection, id: i64, at: Timestamp) -> eyre::Result<()> {
	sqlx::query("UPDATE rank_scan_schedules SET next_at = $2 WHERE id = $1")
		.bind(id)
		.bind(to_db(at))
		.execute(&mut *conn)
		.await
		.wrap_err("moving a rank scan schedule on")?;
	Ok(())
}

pub(crate) async fn stop_schedule(conn: &mut SqliteConnection, id: i64, why: &str, at: Timestamp) -> eyre::Result<()> {
	sqlx::query("UPDATE rank_scan_schedules SET stopped_at = $2, why = $3 WHERE id = $1 AND stopped_at IS NULL")
		.bind(id)
		.bind(to_db(at))
		.bind(why)
		.execute(&mut *conn)
		.await
		.wrap_err("stopping a rank scan schedule")?;
	Ok(())
}

fn schedule_of((id, gmb_id, by, setup, via, every_days, drop_by, created_at, next_at, stopped_at, why): ScheduleRow) -> eyre::Result<Schedule> {
	Ok(Schedule {
		id,
		gmb_id,
		by,
		setup: serde_json::from_str(&setup).wrap_err_with(|| format!("rank scan schedule {id}'s setup"))?,
		via: via.map(|v| v.parse()).transpose().wrap_err_with(|| format!("rank scan schedule {id}'s via"))?,
		every_days: u8::try_from(every_days)?,
		drop_by,
		created_at: from_db(created_at)?,
		next_at: from_db(next_at)?,
		stopped: stopped_at
			.map(|at| eyre::Ok((from_db(at)?, why.ok_or_else(|| eyre::eyre!("rank scan schedule {id} stopped without why"))?)))
			.transpose()?,
	})
}

pub(crate) async fn insert_batch(conn: &mut SqliteConnection, b: &Batch) -> eyre::Result<i64> {
	let (trade, country) = b.category.as_ref().map(|(t, c)| (t.as_str(), c.as_str())).unzip();
	sqlx::query_scalar("INSERT INTO rank_scan_batches (by, kind, title, trade, country, created_at, cut) VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id")
		.bind(b.by)
		.bind(<&str>::from(b.kind))
		.bind(&b.title)
		.bind(trade)
		.bind(country)
		.bind(to_db(b.created_at))
		.bind(serde_json::to_string(&b.cut)?)
		.fetch_one(&mut *conn)
		.await
		.wrap_err("writing a rank scan batch")
}

pub(crate) async fn batch(conn: &mut SqliteConnection, id: i64) -> eyre::Result<Option<Batch>> {
	let row: Option<BatchRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{BATCH} WHERE id = $1")))
		.bind(id)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("loading a rank scan batch")?;
	row.map(batch_of).transpose()
}

/// `by`'s, newest first.
pub(crate) async fn batches(conn: &mut SqliteConnection, by: Uuid) -> eyre::Result<Vec<Batch>> {
	let rows: Vec<BatchRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{BATCH} WHERE by = $1 ORDER BY created_at DESC, id DESC")))
		.bind(by)
		.fetch_all(&mut *conn)
		.await
		.wrap_err("listing rank scan batches")?;
	rows.into_iter().map(batch_of).collect()
}

/// Batch `batch`'s scans, in the order its launcher put them.
pub(crate) async fn of_batch(conn: &mut SqliteConnection, batch: i64) -> eyre::Result<Vec<Scan>> {
	let rows: Vec<ScanRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{SCAN} WHERE s.batch = $1 ORDER BY s.id")))
		.bind(batch)
		.fetch_all(&mut *conn)
		.await
		.wrap_err("listing a batch's rank scans")?;
	rows.into_iter().map(scan_of).collect()
}

fn batch_of((id, by, kind, title, trade, country, created_at, cut): BatchRow) -> eyre::Result<Batch> {
	Ok(Batch {
		id,
		by,
		kind: kind.parse().wrap_err_with(|| format!("rank scan batch {id}'s kind {kind:?}"))?,
		title,
		category: match (trade, country) {
			(Some(t), Some(c)) => Some((t, c)),
			(None, None) => None,
			half => eyre::bail!("rank scan batch {id}'s category is half there: {half:?}"),
		},
		created_at: from_db(created_at)?,
		cut: serde_json::from_str(&cut).wrap_err_with(|| format!("rank scan batch {id}'s cut"))?,
	})
}

fn scan_of((id, gmb_id, by, setup, via, started_at, ended_at, state, why, searches, rivals, spent, cells, schedule, dropped, batch): ScanRow) -> eyre::Result<Scan> {
	Ok(Scan {
		id,
		gmb_id,
		by,
		setup: serde_json::from_str(&setup).wrap_err_with(|| format!("rank scan {id}'s setup"))?,
		via: via.map(|v| v.parse()).transpose().wrap_err_with(|| format!("rank scan {id}'s via"))?,
		started_at: from_db(started_at)?,
		ended_at: ended_at.map(from_db).transpose()?,
		state: state.parse().wrap_err_with(|| format!("rank scan {id}'s state {state:?}"))?,
		why,
		searches,
		rivals,
		spent,
		cells: usize::try_from(cells)?,
		schedule,
		dropped,
		batch,
	})
}
