//! Premises' rows (`migrations/…_premises.up.sql`).

use eyre::WrapErr;
use jiff::Timestamp;
use sa_places::LatLng;
use sqlx::SqliteConnection;
use uuid::Uuid;

use super::{from_db, to_db};
use crate::premises::{Premises, Spec};

const PREMISES: &str = "SELECT id, name, lat, lng, note, created_at FROM premises";

type Row = (i64, String, f64, f64, Option<String>, i64);

/// The owner's, by name.
pub async fn all(conn: &mut SqliteConnection, owner: Uuid) -> eyre::Result<Vec<Premises>> {
	let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{PREMISES} WHERE owner = $1 ORDER BY lower(name), id")))
		.bind(owner)
		.fetch_all(&mut *conn)
		.await
		.wrap_err("listing premises")?;
	rows.into_iter().map(premises).collect()
}

pub async fn of(conn: &mut SqliteConnection, owner: Uuid, id: i64) -> eyre::Result<Option<Premises>> {
	let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{PREMISES} WHERE id = $1 AND owner = $2")))
		.bind(id)
		.bind(owner)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("loading a premises")?;
	row.map(premises).transpose()
}

pub async fn add(conn: &mut SqliteConnection, owner: Uuid, spec: &Spec, now: Timestamp) -> eyre::Result<i64> {
	sqlx::query_scalar("INSERT INTO premises (owner, name, lat, lng, note, created_at) VALUES ($1, $2, $3, $4, $5, $6) RETURNING id")
		.bind(owner)
		.bind(&spec.name)
		.bind(spec.at.lat)
		.bind(spec.at.lng)
		.bind(&spec.note)
		.bind(to_db(now))
		.fetch_one(&mut *conn)
		.await
		.wrap_err("adding a premises")
}

pub async fn set(conn: &mut SqliteConnection, id: i64, spec: &Spec) -> eyre::Result<()> {
	sqlx::query("UPDATE premises SET name = $2, lat = $3, lng = $4, note = $5 WHERE id = $1")
		.bind(id)
		.bind(&spec.name)
		.bind(spec.at.lat)
		.bind(spec.at.lng)
		.bind(&spec.note)
		.execute(&mut *conn)
		.await
		.wrap_err("editing a premises")?;
	Ok(())
}

pub async fn delete(conn: &mut SqliteConnection, id: i64) -> eyre::Result<()> {
	sqlx::query("DELETE FROM premises WHERE id = $1")
		.bind(id)
		.execute(&mut *conn)
		.await
		.wrap_err("deleting a premises")?;
	Ok(())
}

fn premises((id, name, lat, lng, note, created_at): Row) -> eyre::Result<Premises> {
	Ok(Premises {
		id,
		spec: Spec {
			name,
			at: LatLng { lat, lng },
			note,
		},
		created_at: from_db(created_at)?,
	})
}
