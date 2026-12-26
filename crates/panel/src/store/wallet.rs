//! What of a spend falls on a person's wallet on banking, written in the spend's write and sent after it
//! ([`crate::wallet`]); a token's worth; whose wallet a person is on banking.

use eyre::WrapErr;
use jiff::Timestamp;
use sqlx::SqliteConnection;
use uuid::Uuid;

use super::{from_db, to_db};
use crate::wallet::{Charged, Debit};

type Row = (Uuid, Uuid, Option<String>, i64, bool, String);
type UnansweredRow = (Uuid, Uuid, Option<String>, i64, bool, String, bool);
type ChargedRow = (Uuid, Uuid, Option<String>, i64, bool, String, String);

/// What banking is asked to charge, as written.
pub(crate) struct New<'a> {
	pub user: Uuid,
	pub ledger_id: i64,
	pub usd_micros: i64,
	pub by_person: bool,
	pub memo: &'a str,
	pub at: Timestamp,
	/// Owed back whole: refunded once charged.
	pub refund: bool,
}

pub(crate) async fn debit(conn: &mut SqliteConnection, d: &New<'_>) -> eyre::Result<Uuid> {
	assert!(d.usd_micros > 0, "a debit is of something: {}", d.usd_micros);
	let id = Uuid::now_v7();
	sqlx::query("INSERT INTO debits (id, user_id, ledger_id, usd_micros, by_person, memo, at, refund) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)")
		.bind(id)
		.bind(d.user)
		.bind(d.ledger_id)
		.bind(d.usd_micros)
		.bind(d.by_person)
		.bind(d.memo)
		.bind(to_db(d.at))
		.bind(d.refund)
		.execute(&mut *conn)
		.await
		.wrap_err("writing a debit")?;
	Ok(id)
}

/// What `user`'s debits banking may not count yet in a read begun at `read_at`: those not answered
/// before it.
pub(crate) async fn uncounted(conn: &mut SqliteConnection, user: Uuid, read_at: Timestamp) -> eyre::Result<i64> {
	sqlx::query_scalar("SELECT COALESCE(SUM(usd_micros), 0) FROM debits WHERE user_id = $1 AND (answered_at IS NULL OR answered_at >= $2)")
		.bind(user)
		.bind(to_db(read_at))
		.fetch_one(&mut *conn)
		.await
		.wrap_err("summing debits banking may not count yet")
}

/// Every debit banking has not answered, oldest first, with whom it charges there, and whether it is owed back.
pub(crate) async fn unanswered(conn: &mut SqliteConnection) -> eyre::Result<Vec<(Debit, bool)>> {
	let rows: Vec<UnansweredRow> = sqlx::query_as(
		"SELECT d.id, d.user_id, s.auth_subject, d.usd_micros, d.by_person, d.memo, d.refund FROM debits d \
		 LEFT JOIN scope_users s USING (user_id) WHERE d.answered_at IS NULL ORDER BY d.at",
	)
	.fetch_all(&mut *conn)
	.await
	.wrap_err("reading debits to send")?;
	let (rows, back): (Vec<Row>, Vec<bool>) = rows.into_iter().map(|(id, user, subject, n, by, memo, back)| ((id, user, subject, n, by, memo), back)).unzip();
	Ok(listed(rows)?.into_iter().zip(back).collect())
}

/// Every debit owed back that banking charged and has not refunded, oldest first, with its charge there.
pub(crate) async fn unrefunded(conn: &mut SqliteConnection) -> eyre::Result<Vec<(Debit, String)>> {
	let rows: Vec<ChargedRow> = sqlx::query_as(
		"SELECT d.id, d.user_id, s.auth_subject, d.usd_micros, d.by_person, d.memo, d.charge_id FROM debits d \
		 LEFT JOIN scope_users s USING (user_id) WHERE d.refund AND d.charge_id IS NOT NULL AND d.refunded_at IS NULL ORDER BY d.at",
	)
	.fetch_all(&mut *conn)
	.await
	.wrap_err("reading debits to refund")?;
	let (rows, charges): (Vec<Row>, Vec<String>) = rows
		.into_iter()
		.map(|(id, user, subject, n, by, memo, charge)| ((id, user, subject, n, by, memo), charge))
		.unzip();
	Ok(listed(rows)?.into_iter().zip(charges).collect())
}

fn listed(rows: Vec<Row>) -> eyre::Result<Vec<Debit>> {
	rows.into_iter()
		.map(|(id, user, subject, usd_micros, by_person, memo)| {
			Ok(Debit {
				id,
				user,
				subject: subject.ok_or_else(|| eyre::eyre!("debit {id}: {user} has no key on banking, yet was debited"))?,
				usd_micros,
				by_person,
				memo,
			})
		})
		.collect()
}

/// Banking's answer to debit `id`: charged, or refused for good.
pub(crate) async fn answered(conn: &mut SqliteConnection, id: Uuid, answer: Result<&Charged, &str>, at: Timestamp) -> eyre::Result<()> {
	let (charge_id, spilled, refused) = match answer {
		Ok(c) => (Some(c.charge_id.as_str()), Some(c.spilled), None),
		Err(why) => (None, None, Some(why)),
	};
	let done = sqlx::query("UPDATE debits SET answered_at = $2, charge_id = $3, spilled = $4, refused = $5 WHERE id = $1 AND answered_at IS NULL")
		.bind(id)
		.bind(to_db(at))
		.bind(charge_id)
		.bind(spilled)
		.bind(refused)
		.execute(&mut *conn)
		.await
		.wrap_err("writing banking's answer to a debit")?;
	eyre::ensure!(done.rows_affected() == 1, "debit {id} answered twice");
	Ok(())
}

/// Banking's payout refunding debit `id`.
pub(crate) async fn refunded(conn: &mut SqliteConnection, id: Uuid, payout_id: &str, at: Timestamp) -> eyre::Result<()> {
	let done = sqlx::query("UPDATE debits SET refunded_at = $2, payout_id = $3 WHERE id = $1 AND refund AND charge_id IS NOT NULL AND refunded_at IS NULL")
		.bind(id)
		.bind(to_db(at))
		.bind(payout_id)
		.execute(&mut *conn)
		.await
		.wrap_err("writing banking's refund of a debit")?;
	eyre::ensure!(done.rows_affected() == 1, "debit {id} refunded twice, or never charged");
	Ok(())
}

/// What each of the ledger rows `ledger_ids` that debited a wallet debited.
pub(crate) async fn debited(conn: &mut SqliteConnection, ledger_ids: &[i64]) -> eyre::Result<Vec<(i64, i64)>> {
	sqlx::query_as("SELECT ledger_id, usd_micros FROM debits WHERE ledger_id IN (SELECT value FROM json_each($1))")
		.bind(serde_json::to_string(ledger_ids).expect("ids serialise"))
		.fetch_all(&mut *conn)
		.await
		.wrap_err("reading what ledger rows debited")
}

/// A token's worth now, in millionths of a dollar.
pub(crate) async fn rate(conn: &mut SqliteConnection) -> eyre::Result<i64> {
	sqlx::query_scalar("SELECT usd_micros FROM token_rates ORDER BY id DESC LIMIT 1")
		.fetch_one(&mut *conn)
		.await
		.wrap_err("reading a token's worth")
}

/// Every rate a token was set at, newest first: µ$, who, when.
pub(crate) async fn rates(conn: &mut SqliteConnection) -> eyre::Result<Vec<(i64, String, Timestamp)>> {
	let rows: Vec<(i64, String, i64)> = sqlx::query_as("SELECT usd_micros, set_by, set_at FROM token_rates ORDER BY id DESC")
		.fetch_all(&mut *conn)
		.await
		.wrap_err("reading a token's rates")?;
	rows.into_iter().map(|(n, by, at)| Ok((n, by, from_db(at)?))).collect()
}

pub(crate) async fn set_rate(conn: &mut SqliteConnection, usd_micros: i64, by: &str, at: Timestamp) -> eyre::Result<()> {
	sqlx::query("INSERT INTO token_rates (usd_micros, set_by, set_at) VALUES ($1, $2, $3)")
		.bind(usd_micros)
		.bind(by)
		.bind(to_db(at))
		.execute(&mut *conn)
		.await
		.wrap_err("setting a token's worth")?;
	Ok(())
}

/// `user`'s key on banking; `None`: concierge has not told it.
pub(crate) async fn subject(conn: &mut SqliteConnection, user: Uuid) -> eyre::Result<Option<String>> {
	Ok(sqlx::query_scalar::<_, Option<String>>("SELECT auth_subject FROM scope_users WHERE user_id = $1")
		.bind(user)
		.fetch_optional(&mut *conn)
		.await
		.wrap_err("reading a person's key on banking")?
		.flatten())
}
