//! A person's premises: a unit on a street where a GBP of any trade could sit, worth weighing where
//! to open. An area's are those inside its circle, read off where each is, never stored.

use eyre::WrapErr;
use jiff::Timestamp;
use sa_places::LatLng;
use uuid::Uuid;

use crate::{Panel, Refused, store::premises as db};

#[derive(Clone, Debug, PartialEq)]
pub struct Premises {
	pub id: i64,
	pub spec: Spec,
	pub created_at: Timestamp,
}

/// What a person says of one.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
	pub name: String,
	pub at: LatLng,
	pub note: Option<String>,
}
impl Spec {
	/// Trimmed: a name of 1 to 100 characters, a note of at most 1000, none when empty; a point on Earth.
	fn checked(self) -> Result<Self, Refused> {
		let name = self.name.trim().to_owned();
		if name.is_empty() || name.chars().count() > 100 {
			return Err(Refused::Invalid("a premises' name is not empty, at most 100 characters".to_owned()));
		}
		let note = self.note.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
		if note.as_ref().is_some_and(|n| n.chars().count() > 1000) {
			return Err(Refused::Invalid("a premises' note is at most 1000 characters".to_owned()));
		}
		if !(-90. ..=90.).contains(&self.at.lat) || !(-180. ..=180.).contains(&self.at.lng) {
			return Err(Refused::Invalid(format!("{},{} is not on Earth", self.at.lat, self.at.lng)));
		}
		Ok(Self { name, at: self.at, note })
	}
}

impl Panel {
	pub async fn premises(&self, owner: Uuid) -> eyre::Result<Vec<Premises>> {
		db::all(&mut *self.store.pool().acquire().await.wrap_err("a connection for premises")?, owner).await
	}

	pub async fn add_premises(&self, owner: Uuid, spec: Spec, now: Timestamp) -> eyre::Result<Result<Premises, Refused>> {
		let spec = match spec.checked() {
			Ok(s) => s,
			Err(r) => return Ok(Err(r)),
		};
		let mut tx = self.store.begin_write().await?;
		let id = db::add(&mut tx, owner, &spec, now).await?;
		let added = db::of(&mut tx, owner, id).await?.expect("added in this transaction");
		tx.commit().await.wrap_err("committing a premises")?;
		Ok(Ok(added))
	}

	/// Each of `specs` the owner lacks, by name and point, added: an import run again adds nothing.
	pub async fn import_premises(&self, owner: Uuid, specs: Vec<Spec>, now: Timestamp) -> eyre::Result<Result<usize, Refused>> {
		let specs = match specs.into_iter().map(Spec::checked).collect::<Result<Vec<_>, _>>() {
			Ok(s) => s,
			Err(r) => return Ok(Err(r)),
		};
		let mut tx = self.store.begin_write().await?;
		let mut held: Vec<Spec> = db::all(&mut tx, owner).await?.into_iter().map(|p| p.spec).collect();
		let mut added = 0;
		for spec in specs {
			if held.iter().any(|h| h.name == spec.name && h.at == spec.at) {
				continue;
			}
			db::add(&mut tx, owner, &spec, now).await?;
			held.push(spec);
			added += 1;
		}
		tx.commit().await.wrap_err("committing imported premises")?;
		Ok(Ok(added))
	}

	pub async fn set_premises(&self, owner: Uuid, id: i64, spec: Spec) -> eyre::Result<Result<Premises, Refused>> {
		let spec = match spec.checked() {
			Ok(s) => s,
			Err(r) => return Ok(Err(r)),
		};
		let mut tx = self.store.begin_write().await?;
		if db::of(&mut tx, owner, id).await?.is_none() {
			return Ok(Err(Refused::NotFound));
		}
		db::set(&mut tx, id, &spec).await?;
		let set = db::of(&mut tx, owner, id).await?.expect("read in this transaction");
		tx.commit().await.wrap_err("committing a premises' edit")?;
		Ok(Ok(set))
	}

	pub async fn delete_premises(&self, owner: Uuid, id: i64) -> eyre::Result<Result<(), Refused>> {
		let mut tx = self.store.begin_write().await?;
		if db::of(&mut tx, owner, id).await?.is_none() {
			return Ok(Err(Refused::NotFound));
		}
		db::delete(&mut tx, id).await?;
		tx.commit().await.wrap_err("committing a premises' deletion")?;
		Ok(Ok(()))
	}
}
