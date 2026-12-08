use eyre::WrapErr;
use jiff::Timestamp;
use sqlx::SqliteConnection;
use uuid::Uuid;

use super::to_db;
use crate::layouts::{Band, Dock};

pub(crate) async fn read(conn: &mut SqliteConnection, user: Uuid, dock: Dock) -> eyre::Result<Vec<(Band, String)>> {
	let rows: Vec<(String, String)> = sqlx::query_as("SELECT band, layout FROM dock_layouts WHERE user_id = $1 AND dock = $2")
		.bind(user)
		.bind(dock.as_ref())
		.fetch_all(&mut *conn)
		.await
		.wrap_err("reading a dock's layouts")?;
	rows.into_iter().map(|(band, layout)| Ok((band.parse()?, layout))).collect()
}

pub(crate) async fn save(conn: &mut SqliteConnection, user: Uuid, dock: Dock, band: Band, layout: &str, now: Timestamp) -> eyre::Result<()> {
	sqlx::query(
		"INSERT INTO dock_layouts (user_id, dock, band, layout, saved_at) VALUES ($1, $2, $3, $4, $5) \
		 ON CONFLICT (user_id, dock, band) DO UPDATE SET layout = excluded.layout, saved_at = excluded.saved_at",
	)
	.bind(user)
	.bind(dock.as_ref())
	.bind(band.as_ref())
	.bind(layout)
	.bind(to_db(now))
	.execute(&mut *conn)
	.await
	.wrap_err("saving a dock's layout")?;
	Ok(())
}

pub(crate) async fn forget(conn: &mut SqliteConnection, user: Uuid, dock: Dock) -> eyre::Result<()> {
	sqlx::query("DELETE FROM dock_layouts WHERE user_id = $1 AND dock = $2")
		.bind(user)
		.bind(dock.as_ref())
		.execute(&mut *conn)
		.await
		.wrap_err("forgetting a dock's layouts")?;
	Ok(())
}
