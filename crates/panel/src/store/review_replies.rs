//! The replies drafted to GBPs' reviews.

use eyre::WrapErr;
use sqlx::SqliteConnection;

/// A reply to a review, as it was written and its GBP's owner left it.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct ReviewReply {
	/// Google's id of the review.
	#[sqlx(rename = "review_id")]
	pub review: String,
	pub body: String,
	/// The review's text as it was written to; `None`, stars alone.
	pub answers: Option<String>,
}

pub(crate) async fn of(conn: &mut SqliteConnection, gmb: i64) -> eyre::Result<Vec<ReviewReply>> {
	sqlx::query_as("SELECT review_id, body, answers FROM review_drafts WHERE gmb_id = $1 ORDER BY review_id")
		.bind(gmb)
		.fetch_all(&mut *conn)
		.await
		.wrap_err("reading the replies to a GBP's reviews")
}

pub(crate) async fn keep(conn: &mut SqliteConnection, gmb: i64, r: &ReviewReply) -> eyre::Result<()> {
	sqlx::query(
		"INSERT INTO review_drafts (gmb_id, review_id, body, answers) VALUES ($1, $2, $3, $4) \
		 ON CONFLICT (gmb_id, review_id) DO UPDATE SET body = excluded.body, answers = excluded.answers",
	)
	.bind(gmb)
	.bind(&r.review)
	.bind(&r.body)
	.bind(&r.answers)
	.execute(&mut *conn)
	.await
	.wrap_err("keeping a reply to a review")?;
	Ok(())
}
