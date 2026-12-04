//! Areas: geography, everyone's. The kit lists a caller's GBPs by one; a study is framed by one.

use eyre::WrapErr;
use gmaps_optimal_placement_core::{
	Cover,
	definition::{MAX_RADIUS_M, MAX_STEP_M, STEP_UNIT_M},
};
use jiff::Timestamp;
use sa_places::{LatLng, Locality, Suggestion};
use sa_wire::{
	gbp::Country,
	prices::{PlacesRequest, Spender},
};
use uuid::Uuid;

use crate::{Panel, Refused, store::areas as db};

/// A circle on the map, everyone's: the kit's `/<slug>/` lists a caller's GBPs in it, a study's frame.
#[derive(Clone, Debug)]
pub struct Area {
	pub slug: String,
	pub name: String,
	/// ISO 3166-1 alpha-2.
	pub country: String,
	pub center: LatLng,
	pub radius_m: i64,
	/// The locality's place it was drawn from: a point's outline to see it by, a city's own.
	pub city: Option<String>,
	pub mode: Mode,
	/// Metres between its lattice's nodes; none: read off the people under it.
	pub step_m: Option<u32>,
	pub created_by: Uuid,
	pub created_at: Timestamp,
}

/// What a study of an area stands on: a city's lattice, which every study of the city shares, or a
/// point's own.
#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
	/// The commune the grid names `place`; the area's circle is the frame `cover` draws of its people.
	City {
		place: String,
		cover: Cover,
	},
	Point,
}

/// An area as asked for: a city's circle as the grid frames it.
#[derive(Clone, Debug)]
pub struct NewArea {
	pub name: String,
	pub center: LatLng,
	pub radius_m: i64,
	pub city: Option<String>,
	pub mode: Mode,
}

impl Panel {
	pub async fn area(&self, slug: &str) -> eyre::Result<Option<Area>> {
		db::area(&mut *self.store.pool().acquire().await.wrap_err("a connection for an area")?, slug).await
	}

	pub async fn areas(&self) -> eyre::Result<Vec<Area>> {
		db::areas(&mut *self.store.pool().acquire().await.wrap_err("a connection for areas")?).await
	}

	/// Area `slug` drawn as `new` asks, over what it was if `user` drew it; its country its city's
	/// (Places), else its centre's.
	pub async fn put_area(&self, by: Spender<PlacesRequest>, slug: &str, new: NewArea, now: Timestamp) -> eyre::Result<Result<Area, Refused>> {
		let user = by.user();
		if !sa_wire::ids::is_slug(slug) || slug.contains('_') {
			return Ok(Err(Refused::Invalid(format!("{slug:?}: an area's link is lowercase letters, digits and dashes"))));
		}
		let NewArea { name, center, radius_m, city, mode } = new;
		let Some(name) = Some(name.trim().to_owned()).filter(|n| !n.is_empty()) else {
			return Ok(Err(Refused::Invalid("an area has a name".to_owned())));
		};
		if !(1..=MAX_RADIUS_M as i64).contains(&radius_m) {
			return Ok(Err(Refused::Invalid(format!("a study frames 1 m to {} km", MAX_RADIUS_M / 1000.))));
		}
		assert!(matches!(mode, Mode::Point) || city.is_some(), "a city's area is drawn from its locality");
		let country = match &city {
			Some(place_id) => match self.locality(by, place_id).await? {
				Ok(l) => l.country,
				Err(e) => return Ok(Err(e)),
			},
			None => {
				let purse = self.purse(by);
				let payer = self.payer(by.user(), None, Some(&purse)).await?;
				match self.google.country_at(center, &payer).await {
					Ok(Some(c)) => c,
					Ok(None) => return Ok(Err(Refused::Invalid("an area's centre is in a country".to_owned()))),
					Err(e) => return Ok(Err(crate::gmbs::places_error(e)?)),
				}
			}
		};
		let mut tx = self.store.begin_write().await?;
		let was = db::area(&mut tx, slug).await?;
		if let Some(was) = &was
			&& was.created_by != user
		{
			return Ok(Err(Refused::Conflict(format!("/{slug}/ is {} already", was.name))));
		}
		let area = Area {
			slug: slug.to_owned(),
			name,
			country,
			center,
			radius_m,
			city,
			mode,
			step_m: was.and_then(|w| w.step_m),
			created_by: user,
			created_at: now,
		};
		db::put_area(&mut tx, &area).await?;
		tx.commit().await.wrap_err("committing an area")?;
		Ok(Ok(area))
	}

	/// Area `slug`'s lattice at `step_m`, none being the one read off its people, if `user` drew it.
	pub async fn put_step(&self, user: Uuid, slug: &str, step_m: Option<u32>) -> eyre::Result<Result<Area, Refused>> {
		if let Some(s) = step_m
			&& !(s <= MAX_STEP_M && s > 0 && s % STEP_UNIT_M == 0)
		{
			return Ok(Err(Refused::Invalid(format!("a step is a multiple of {STEP_UNIT_M} m up to {MAX_STEP_M} m, not {s} m"))));
		}
		let mut tx = self.store.begin_write().await?;
		let Some(mut area) = db::area(&mut tx, slug).await? else {
			return Ok(Err(Refused::NotFound));
		};
		if area.created_by != user {
			return Ok(Err(Refused::Conflict(format!("/{slug}/ is {}'s to step", area.name))));
		}
		area.step_m = step_m;
		db::put_step(&mut tx, slug, step_m).await?;
		tx.commit().await.wrap_err("committing an area's step")?;
		Ok(Ok(area))
	}

	/// Cities and towns `input` may be heading for, in the countries served; paid by `by`.
	pub async fn cities(&self, by: Spender<PlacesRequest>, input: &str) -> eyre::Result<Result<Vec<Suggestion>, Refused>> {
		let purse = self.purse(by);
		let payer = self.payer(by.user(), None, Some(&purse)).await?;
		let regions: Vec<&str> = <Country as strum::VariantArray>::VARIANTS.iter().map(|c| c.as_str()).collect();
		match self.google.suggest(input, &regions, &["(cities)"], &payer).await {
			Ok(found) => Ok(Ok(found)),
			Err(e) => Ok(Err(crate::gmbs::places_error(e)?)),
		}
	}

	pub async fn locality(&self, by: Spender<PlacesRequest>, place_id: &str) -> eyre::Result<Result<Locality, Refused>> {
		let purse = self.purse(by);
		let payer = self.payer(by.user(), None, Some(&purse)).await?;
		match self.google.locality(place_id, &payer).await {
			Ok(l) => Ok(Ok(l)),
			Err(e) => Ok(Err(crate::gmbs::places_error(e)?)),
		}
	}

	/// The city or town `at` lies in; `None` outside any.
	pub async fn locality_at(&self, by: Spender<PlacesRequest>, at: LatLng) -> eyre::Result<Result<Option<Locality>, Refused>> {
		let purse = self.purse(by);
		let payer = self.payer(by.user(), None, Some(&purse)).await?;
		match self.google.locality_at(at, &payer).await {
			Ok(l) => Ok(Ok(l)),
			Err(e) => Ok(Err(crate::gmbs::places_error(e)?)),
		}
	}
}
