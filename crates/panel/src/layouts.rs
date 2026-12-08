//! A person's own arrangement of a page's dock (tilers' layout JSON, opaque here), one per width
//! band; with none, the page shows its seed.

use eyre::WrapErr;
use jiff::Timestamp;
use uuid::Uuid;

use crate::{Panel, Refused, store::layouts as db};

/// A page laid out in a dock.
#[derive(Clone, Copy, Debug, Eq, PartialEq, strum::AsRefStr, strum::EnumString, schemars::JsonSchema, serde::Deserialize)]
#[strum(serialize_all = "snake_case")]
#[serde(rename_all = "snake_case")]
pub enum Dock {
	AdminTokens,
}

/// tilers' width bands, each with an arrangement of its own.
#[derive(Clone, Copy, Debug, Eq, PartialEq, strum::AsRefStr, strum::EnumString, schemars::JsonSchema, serde::Deserialize)]
#[strum(serialize_all = "snake_case")]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "DockBand")]
pub enum Band {
	Sm,
	Md,
	Xl,
}

const MAX_BYTES: usize = 64 * 1024;

impl Panel {
	pub async fn layouts(&self, user: Uuid, dock: Dock) -> eyre::Result<Vec<(Band, String)>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for a dock's layouts")?;
		db::read(&mut conn, user, dock).await
	}

	pub async fn save_layout(&self, user: Uuid, dock: Dock, band: Band, layout: &str, now: Timestamp) -> eyre::Result<Result<(), Refused>> {
		if layout.len() > MAX_BYTES {
			return Ok(Err(Refused::TooLarge(format!("a layout is at most {MAX_BYTES} bytes, this one {}", layout.len()))));
		}
		if let Err(e) = serde_json::from_str::<serde_json::Value>(layout) {
			return Ok(Err(Refused::Invalid(format!("a layout is JSON: {e}"))));
		}
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection to save a layout")?;
		db::save(&mut conn, user, dock, band, layout, now).await?;
		Ok(Ok(()))
	}

	/// Back to the page's seed, in every band.
	pub async fn reset_layouts(&self, user: Uuid, dock: Dock) -> eyre::Result<()> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection to reset layouts")?;
		db::forget(&mut conn, user, dock).await
	}
}
