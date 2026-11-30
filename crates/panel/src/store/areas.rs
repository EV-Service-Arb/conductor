//! The areas' rows (`migrations/…_area_lattices.up.sql`).

use eyre::{WrapErr, bail};
use gmaps_optimal_placement_core::Cover;
use sqlx::SqliteConnection;
use uuid::Uuid;

use super::{from_db, to_db};
use crate::areas::{Area, Mode};

const AREA: &str = "SELECT slug, name, country, city, mode, place, lat, lng, radius_m, step_m, created_by, created_at FROM areas";

type AreaRow = (String, String, String, Option<String>, String, Option<String>, f64, f64, i64, Option<u32>, Uuid, i64);

pub async fn area(conn: &mut SqliteConnection, slug: &str) -> eyre::Result<Option<Area>> {
	let row: Option<AreaRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{AREA} WHERE slug = $1")))
		.bind(slug)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("loading an area")?;
	row.map(area_of).transpose()
}

pub async fn areas(conn: &mut SqliteConnection) -> eyre::Result<Vec<Area>> {
	let rows: Vec<AreaRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!("{AREA} ORDER BY slug")))
		.fetch_all(&mut *conn)
		.await
		.wrap_err("listing areas")?;
	rows.into_iter().map(area_of).collect()
}

/// Over what the slug held, its step kept.
pub async fn put_area(conn: &mut SqliteConnection, a: &Area) -> eyre::Result<()> {
	sqlx::query(
		"INSERT INTO areas (slug, name, country, city, mode, place, lat, lng, radius_m, created_by, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) \
		 ON CONFLICT (slug) DO UPDATE SET name = excluded.name, country = excluded.country, city = excluded.city, mode = excluded.mode, \
		 place = excluded.place, lat = excluded.lat, lng = excluded.lng, radius_m = excluded.radius_m",
	)
	.bind(&a.slug)
	.bind(&a.name)
	.bind(&a.country)
	.bind(&a.city)
	.bind(match &a.mode {
		Mode::City { cover: Cover::Core, .. } => "core",
		Mode::City { cover: Cover::Hull, .. } => "hull",
		Mode::Point => "point",
	})
	.bind(match &a.mode {
		Mode::City { place, .. } => Some(place),
		Mode::Point => None,
	})
	.bind(a.center.lat)
	.bind(a.center.lng)
	.bind(a.radius_m)
	.bind(a.created_by)
	.bind(to_db(a.created_at))
	.execute(&mut *conn)
	.await
	.wrap_err("writing an area")?;
	Ok(())
}

pub async fn put_step(conn: &mut SqliteConnection, slug: &str, step_m: Option<u32>) -> eyre::Result<()> {
	sqlx::query("UPDATE areas SET step_m = $1 WHERE slug = $2")
		.bind(step_m)
		.bind(slug)
		.execute(&mut *conn)
		.await
		.wrap_err("writing an area's step")?;
	Ok(())
}

fn area_of((slug, name, country, city, mode, place, lat, lng, radius_m, step_m, created_by, created_at): AreaRow) -> eyre::Result<Area> {
	let mode = match (mode.as_str(), place) {
		("point", None) => Mode::Point,
		("core", Some(place)) => Mode::City { place, cover: Cover::Core },
		("hull", Some(place)) => Mode::City { place, cover: Cover::Hull },
		(mode, place) => bail!("area {slug} is {mode:?} of place {place:?}, which the table's checks refuse"),
	};
	Ok(Area {
		slug,
		name,
		country,
		center: sa_places::LatLng { lat, lng },
		radius_m,
		city,
		mode,
		step_m,
		created_by,
		created_at: from_db(created_at)?,
	})
}
