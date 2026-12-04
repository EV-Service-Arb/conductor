//! Replies to a GBP's reviews (docs/ARCHITECTURE.md, Replies to reviews): what their writer works from, and
//! the drafts kept, one a review.

use eyre::WrapErr;
use sa_wire::gbp::Country;
use uuid::Uuid;

pub use crate::store::review_replies::ReviewReply;
use crate::{
	Panel, Refused,
	categories::{Body, Key},
	gmbs::GoogleCategory,
	store::{gmbs as gmbs_db, review_replies as db},
	tokens::is_open,
};

/// What Google takes, in bytes.
const REPLY_MAX: usize = 4096;

/// A GBP as the writer of its replies knows it.
pub struct Replies {
	pub name: String,
	/// Its country, and what it does in that country's language: its category's keywords, else its trade's
	/// name. `None`, not known.
	pub services: Option<(Country, Vec<String>)>,
	pub drafts: Vec<ReviewReply>,
}

impl Panel {
	/// The owner's GBP `id`, as its replies' writer knows it.
	pub async fn review_replies(&self, owner: Uuid, id: i64) -> eyre::Result<Result<Replies, Refused>> {
		let mut conn = self.store.pool().acquire().await.wrap_err("a connection for replies to reviews")?;
		let Some(gmb) = gmbs_db::gmb_of(&mut conn, Some(owner), id).await? else {
			return Ok(Err(Refused::NotFound));
		};
		let drafts = db::of(&mut conn, id).await?;
		drop(conn);
		let services = match (gmb.trade, gmb.country) {
			(Some(trade), Some(country)) => {
				let key = Key {
					owner,
					trade: GoogleCategory::find(country.code, &trade)?,
					country: country.code,
				};
				let body = self.category(key).await?.map_or_else(|| Body::empty(key), |c| c.head.body);
				Some((country.code, body.keywords.into_iter().map(|k| k.text).collect()))
			}
			_ => None,
		};
		Ok(Ok(Replies { name: gmb.name, services, drafts }))
	}

	/// `reply` kept to a review of the owner's GBP `id`, trimmed, in place of the one there.
	pub async fn keep_review_reply(&self, owner: Uuid, id: i64, mut reply: ReviewReply) -> eyre::Result<Result<ReviewReply, Refused>> {
		reply.body = reply.body.trim().to_owned();
		if reply.body.is_empty() || reply.body.len() > REPLY_MAX {
			return Ok(Err(Refused::Invalid(format!("a reply is not empty, at most {REPLY_MAX} bytes"))));
		}
		let mut tx = self.store.begin_write().await?;
		if !is_open(&mut tx).await? {
			return Ok(Err(Refused::Closed));
		}
		if gmbs_db::gmb_of(&mut tx, Some(owner), id).await?.is_none() {
			return Ok(Err(Refused::NotFound));
		}
		db::keep(&mut tx, id, &reply).await?;
		tx.commit().await.wrap_err("committing a reply to a review")?;
		Ok(Ok(reply))
	}
}
