//! banking's ScopeLedger over gRPC in the scope `sa`: the conductor's [`Bank`] — SA's
//! unit, a person's wallet under their mandate, the debits charged to it and refunded — and the mandate a person is
//! asked to grant.
//!
//! banking proves the conductor twice: the client certificate (mTLS; banking maps its fingerprint to the client
//! `conductor`) and a `typ=service` token whose `sub` is that same client, minted over the same channel
//! (`ScopeAuthService.MintServiceToken`) and renewed before it lapses.
//!
//! Amounts there are decimal USDT; here millionths of a dollar.

use std::time::Duration;

use evbanking_contracts::scope::v1::{
	self as pb, MandateOperation, MintServiceTokenRequest, mandate_request_service_client::MandateRequestServiceClient, scope_auth_service_client::ScopeAuthServiceClient,
	scope_ledger_service_client::ScopeLedgerServiceClient,
};
use jiff::Timestamp;
use sa_panel::wallet::{Balance, Bank, BankError, Charged, Debit, Pending};
use tokio::time::Instant;
use tonic::{
	Code, Request, Status,
	metadata::{Ascii, MetadataValue},
	transport::{Certificate, Channel, ClientTlsConfig, Endpoint, Identity},
};
use zeroize::Zeroizing;

const SCOPE: &str = "sa";
/// The account every debit is credited to; the grant's prefix is `conductor:`.
const SPENT: &str = "conductor:spent";
/// A short bound costs a retry: a debit is sent again by the next pass, under the same key.
const CALL_TIMEOUT: Duration = Duration::from_secs(4);
/// A token's refresh margin is a fifth of the life banking granted, within these bounds.
const MARGIN_SECS: (i64, i64) = (5, 60);
/// A token arriving with less life than this is a clock or TTL gone wrong.
const MIN_LIFETIME_SECS: i64 = 5;
/// banking lets a client mint once per 5 s.
const MIN_MINT_INTERVAL: Duration = Duration::from_secs(5);
/// Debits banking did not answer are sent again this often.
const RESEND_EVERY: Duration = Duration::from_secs(30);
/// A mandate request is handed out again until this long before banking lets it lapse.
const REQUEST_MARGIN_SECS: i64 = 300;

type Bearer = MetadataValue<Ascii>;

/// Where banking's ScopeLedger listens, how the conductor proves itself to it, and the caps it asks a mandate for.
pub struct BankingConfig {
	/// `https://host:port`.
	pub addr: String,
	pub ca_pem: String,
	pub client_cert_pem: String,
	pub client_key_pem: Zeroizing<String>,
	/// Decimal dollars, as MANDATE_CAP_PER_OP and MANDATE_CAP_24H give them.
	pub cap_per_op: String,
	pub cap_24h: String,
}

impl std::fmt::Debug for BankingConfig {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.debug_struct("BankingConfig").field("addr", &self.addr).finish_non_exhaustive()
	}
}

/// The conductor's client of banking's ScopeLedger.
pub struct Banking {
	ledger: ScopeLedgerServiceClient<Channel>,
	mandates: MandateRequestServiceClient<Channel>,
	minter: ScopeAuthServiceClient<Channel>,
	token: tokio::sync::Mutex<Token>,
	opened: tokio::sync::OnceCell<()>,
	caps: (i64, i64),
	asked: tokio::sync::Mutex<Option<(String, i64)>>,
}
impl Banking {
	/// Lazy: a banking down at boot is a failed call later, not a failed boot.
	pub fn connect(config: &BankingConfig) -> eyre::Result<Self> {
		let cap = |var: &str, s: &str| {
			micros(s)
				.map_err(|e| e.wrap_err(var.to_owned()))
				.and_then(|m| if m > 0 { Ok(m) } else { Err(eyre::eyre!("{var} must be above 0")) })
		};
		let caps = (cap("MANDATE_CAP_PER_OP", &config.cap_per_op)?, cap("MANDATE_CAP_24H", &config.cap_24h)?);
		eyre::ensure!(caps.1 >= caps.0, "MANDATE_CAP_24H is at least MANDATE_CAP_PER_OP");
		let tls = ClientTlsConfig::new()
			.ca_certificate(Certificate::from_pem(&config.ca_pem))
			.identity(Identity::from_pem(&config.client_cert_pem, config.client_key_pem.as_bytes()));
		let channel = Endpoint::from_shared(config.addr.clone())
			.map_err(|e| eyre::eyre!("SCOPE_LEDGER_ADDR {}: {e}", config.addr))?
			.timeout(CALL_TIMEOUT)
			.connect_timeout(CALL_TIMEOUT)
			.tls_config(tls)
			.map_err(|e| eyre::eyre!("the ScopeLedger TLS files: {e}"))?
			.connect_lazy();
		Ok(Self {
			ledger: ScopeLedgerServiceClient::new(channel.clone()),
			mandates: MandateRequestServiceClient::new(channel.clone()),
			minter: ScopeAuthServiceClient::new(channel),
			token: tokio::sync::Mutex::new(Token::default()),
			opened: tokio::sync::OnceCell::new(),
			caps,
			asked: tokio::sync::Mutex::new(None),
		})
	}

	async fn ask_mandate(&self) -> Result<String, BankError> {
		let mut asked = self.asked.lock().await;
		let now = Timestamp::now().as_second();
		if let Some((url, until)) = asked.as_ref().filter(|(_, until)| until - now > REQUEST_MARGIN_SECS) {
			tracing::debug!(until, "mandate request handed out again");
			return Ok(url.clone());
		}
		let request = self
			.send(&self.mandates, mandate_request(self.caps, now), |mut c, r| async move { c.create_mandate_request(r).await })
			.await
			.map_err(|s| from_status("CreateMandateRequest", &s))?;
		*asked = Some((request.grant_url.clone(), request.expires_at));
		Ok(request.grant_url)
	}

	async fn send<C, T, R, Fut>(&self, client: &C, message: T, call: impl FnOnce(C, Request<T>) -> Fut) -> Result<R, Status>
	where
		C: Clone,
		Fut: Future<Output = Result<tonic::Response<R>, Status>>, {
		let (bearer, generation) = self.bearer().await.map_err(|why| Status::unavailable(format!("no service token: {why}")))?;
		let mut request = Request::new(message);
		request.metadata_mut().insert("authorization", bearer);
		let answer = call(client.clone(), request).await;
		if let Err(s) = &answer
			&& s.code() == Code::Unauthenticated
		{
			let mut token = self.token.lock().await;
			if token.held.as_ref().is_some_and(|h| h.3 == generation) {
				token.held = None;
			}
		}
		answer.map(tonic::Response::into_inner)
	}

	/// A bearer good for one call, and its generation. One mint at a time: a burst mints once.
	async fn bearer(&self) -> Result<(Bearer, u64), String> {
		let mut token = self.token.lock().await;
		let now = Timestamp::now().as_second();
		if let Some((bearer, expires_at, margin, generation)) = &token.held
			&& expires_at - now >= *margin
		{
			return Ok((bearer.clone(), *generation));
		}
		if token.last_mint.is_some_and(|at| at.elapsed() < MIN_MINT_INTERVAL) {
			return Err("the next mint is not due yet".to_owned());
		}
		token.last_mint = Some(Instant::now());
		let mut request = Request::new(MintServiceTokenRequest {});
		request.set_timeout(CALL_TIMEOUT);
		let minted = self
			.minter
			.clone()
			.mint_service_token(request)
			.await
			.map_err(|s| format!("MintServiceToken: {:?}: {}", s.code(), s.message().chars().take(200).collect::<String>()))?
			.into_inner();
		let secret = Zeroizing::new(minted.token);
		let lifetime = minted.expires_at - now;
		if secret.is_empty() || lifetime < MIN_LIFETIME_SECS {
			return Err(format!("MintServiceToken answered a token valid for {lifetime} s"));
		}
		let mut bearer: Bearer = format!("Bearer {}", *secret)
			.parse()
			.map_err(|_| "MintServiceToken answered a token that is no header value".to_owned())?;
		bearer.set_sensitive(true);
		token.generations += 1;
		let generation = token.generations;
		token.held = Some((bearer.clone(), minted.expires_at, lifetime.div_euclid(5).clamp(MARGIN_SECS.0, MARGIN_SECS.1), generation));
		Ok((bearer, generation))
	}
}

/// Tells banking what a token is worth, then sends every debit as it is written, and every refund of one
/// charged, again until answered, until `shutdown`.
pub async fn run(panel: sa_panel::Panel, mut shutdown: tokio::sync::watch::Receiver<bool>) {
	if let Err(e) = panel.publish_unit().await {
		crate::report(&e, "telling banking what a token is worth");
	}
	while !*shutdown.borrow() {
		if let Err(e) = panel.send_debits(Timestamp::now()).await {
			crate::report(&e, "sending debits to banking");
		}
		if let Err(e) = panel.send_refunds(Timestamp::now()).await {
			crate::report(&e, "sending refunds to banking");
		}
		tokio::select! {
			() = panel.debits_due() => {}
			() = tokio::time::sleep(RESEND_EVERY) => {}
			_ = shutdown.changed() => return,
		}
	}
}

#[derive(Default)]
struct Token {
	/// The bearer, its expiry and margin, and its generation.
	held: Option<(Bearer, i64, i64, u64)>,
	last_mint: Option<Instant>,
	generations: u64,
}

impl std::fmt::Debug for Banking {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.debug_struct("Banking").field("account_opened", &self.opened.initialized()).finish_non_exhaustive()
	}
}

impl Bank for Banking {
	fn balance<'a>(&'a self, subject: &'a str) -> Pending<'a, Result<Option<Balance>, BankError>> {
		Box::pin(async move {
			let message = pb::GetUserBalanceRequest {
				scope: SCOPE.to_owned(),
				auth_subject: subject.to_owned(),
			};
			let b = match self.send(&self.ledger, message, |mut c, r| async move { c.get_user_balance(r).await }).await {
				Ok(b) => b,
				Err(s) if s.code() == Code::FailedPrecondition && s.message() == "mandate_required" => return Ok(None),
				Err(s) => return Err(from_status("GetUserBalance", &s)),
			};
			let protocol = |e: eyre::Report| BankError::Unavailable(e.wrap_err("GetUserBalance"));
			let m = b.mandate.ok_or_else(|| protocol(eyre::eyre!("a balance with no mandate")))?;
			Ok(Some(Balance {
				available: micros(&b.available).map_err(protocol)?,
				cap_per_op: micros(&m.cap_per_op).map_err(protocol)?,
				left_24h: micros(&m.cap_24h).map_err(protocol)? - micros(&m.used_24h).map_err(protocol)?,
			}))
		})
	}

	fn charge<'a>(&'a self, d: &'a Debit) -> Pending<'a, Result<Charged, BankError>> {
		Box::pin(async move {
			self.opened
				.get_or_try_init(|| async {
					let message = pb::OpenAccountRequest {
						scope: SCOPE.to_owned(),
						label: SPENT.to_owned(),
						idempotency_key: format!("open:{SPENT}"),
					};
					self.send(&self.ledger, message, |mut c, r| async move { c.open_account(r).await })
						.await
						.map_err(|s| from_status("OpenAccount", &s))?;
					Ok::<_, BankError>(())
				})
				.await?;
			let send = |message| self.send(&self.ledger, message, |mut c, r| async move { c.charge(r).await });
			let c = match send(charge_request(d)).await {
				// banking holds a charge under this key already, so the mark reads it back and draws nothing
				Err(s) if charged_marked(d, &s) =>
					send(pb::ChargeRequest {
						started_by_person: true,
						..charge_request(d)
					})
					.await,
				answer => answer,
			}
			.map_err(|s| from_status("Charge", &s))?;
			Ok(Charged {
				spilled: micros(&c.spilled).map_err(|e| BankError::Unavailable(e.wrap_err(format!("Charge {}", c.charge_id))))?,
				charge_id: c.charge_id,
			})
		})
	}

	fn refund<'a>(&'a self, d: &'a Debit, charge_id: &'a str) -> Pending<'a, Result<String, BankError>> {
		Box::pin(async move {
			let message = pb::PayoutRequest {
				scope: SCOPE.to_owned(),
				from_label: SPENT.to_owned(),
				lines: vec![pb::PayoutLine {
					auth_subject: d.subject.clone(),
					amount: usdt(d.usd_micros),
				}],
				idempotency_key: format!("refund:{}", d.id),
				subject_ref: format!("sa_debit:{}", d.id),
				memo: d.memo.clone(),
				reason: pb::PayoutReason::Refund.into(),
				refund_of_charge: charge_id.to_owned(),
			};
			let p = self
				.send(&self.ledger, message, |mut c, r| async move { c.payout(r).await })
				.await
				.map_err(|s| from_status("Payout", &s))?;
			Ok(p.payout_id)
		})
	}

	fn mandate_url(&self) -> Pending<'_, Result<String, BankError>> {
		Box::pin(self.ask_mandate())
	}

	fn publish_unit(&self, usd_micros: i64) -> Pending<'_, eyre::Result<()>> {
		Box::pin(async move {
			let message = pb::PublishUnitRequest {
				scope: SCOPE.to_owned(),
				name: "SA Tokens".to_owned(),
				symbol: "SAT".to_owned(),
				usd_micros: u64::try_from(usd_micros).map_err(|_| eyre::eyre!("a token's worth of {usd_micros} µ$"))?,
			};
			self.send(&self.ledger, message, |mut c, r| async move { c.publish_unit(r).await })
				.await
				.map_err(|s| from_status("PublishUnit", &s))?;
			Ok(())
		})
	}
}

/// What SA asks a person to grant: charges to their SA account alone.
fn mandate_request((per_op, day): (i64, i64), now: i64) -> pb::CreateMandateRequestRequest {
	pb::CreateMandateRequestRequest {
		scope: SCOPE.to_owned(),
		// r[impl wallet.own_account]
		operations: vec![MandateOperation::Charge.into()],
		cap_per_op: usdt(per_op),
		cap_24h: usdt(day),
		cap_outstanding: String::new(),
		cap_book_fill_24h: String::new(),
		mandate_expires_at: 0,
		idempotency_key: format!("mandate:{per_op}:{day}:{now}"),
	}
}

fn charge_request(d: &Debit) -> pb::ChargeRequest {
	pb::ChargeRequest {
		scope: SCOPE.to_owned(),
		auth_subject: d.subject.clone(),
		amount: usdt(d.usd_micros),
		to_label: SPENT.to_owned(),
		idempotency_key: format!("debit:{}", d.id),
		subject_ref: format!("sa_debit:{}", d.id),
		memo: d.memo.clone(),
		// r[impl wallet.own_account]
		started_by_person: false, // whoever did: marked, banking takes a shortfall from main under a mandate granted with SPILL
	}
}

/// Whether banking charged `d` when SA still marked a person's own: the mark is among the terms its key stands for.
fn charged_marked(d: &Debit, refused: &Status) -> bool {
	d.by_person && refused.code() == Code::AlreadyExists && refused.message() == "idempotency_conflict"
}

/// banking's reason passes on only when it looks like one.
fn from_status(rpc: &str, status: &Status) -> BankError {
	let message = status.message();
	match status.code() {
		Code::FailedPrecondition | Code::PermissionDenied | Code::InvalidArgument | Code::AlreadyExists | Code::NotFound => {
			let machine = (1..=64).contains(&message.len()) && message.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
			BankError::Refused(if machine {
				message.to_owned()
			} else {
				format!("{rpc} refused: {}", message.chars().take(200).collect::<String>())
			})
		}
		code => BankError::Unavailable(eyre::eyre!("{rpc}: {code:?}: {}", message.chars().take(200).collect::<String>())),
	}
}

/// Millionths of a dollar as decimal USDT.
fn usdt(micros: i64) -> String {
	let (sign, m) = if micros < 0 { ("-", micros.unsigned_abs()) } else { ("", micros.unsigned_abs()) };
	let frac = format!("{:06}", m % 1_000_000);
	let frac = frac.trim_end_matches('0');
	match frac {
		"" => format!("{sign}{}", m.div_euclid(1_000_000)),
		f => format!("{sign}{}.{f}", m.div_euclid(1_000_000)),
	}
}

/// Decimal USDT as millionths of a dollar: past six places is no amount banking sends.
fn micros(s: &str) -> eyre::Result<i64> {
	let (sign, digits) = s.strip_prefix('-').map_or((1, s), |d| (-1, d));
	let (whole, frac) = digits.split_once('.').map_or((digits, None), |(w, f)| (w, Some(f)));
	let digit = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
	eyre::ensure!(digit(whole) && frac.is_none_or(|f| digit(f) && f.len() <= 6), "{s:?} is no USDT amount");
	let frac = frac.unwrap_or("");
	let whole: i64 = whole.parse().map_err(|e| eyre::eyre!("{s:?}: {e}"))?;
	let frac: i64 = format!("{frac:0<6}").parse().map_err(|e| eyre::eyre!("{s:?}: {e}"))?;
	whole
		.checked_mul(1_000_000)
		.and_then(|w| w.checked_add(frac))
		.map(|m| sign * m)
		.ok_or_else(|| eyre::eyre!("{s:?} overflows"))
}

#[cfg(test)]
mod tests {
	use super::*;

	// r[verify wallet.own_account]
	#[test]
	fn nothing_asked_of_banking_lets_a_charge_reach_main() {
		let asked = mandate_request((100_000_000, 300_000_000), 1);
		assert_eq!(asked.operations, [i32::from(MandateOperation::Charge)]);
		let mut debit = Debit {
			id: uuid::Uuid::nil(),
			user: uuid::Uuid::nil(),
			subject: "someone".to_owned(),
			usd_micros: 1,
			by_person: true,
			memo: "The map".to_owned(),
		};
		assert!(!charge_request(&debit).started_by_person, "a person's own is not marked either");

		let conflict = Status::already_exists("idempotency_conflict");
		assert!(charged_marked(&debit, &conflict), "charged when it was: read back under the mark");
		assert!(
			!charged_marked(&debit, &Status::failed_precondition("insufficient_funds")),
			"a shortfall is never asked again marked"
		);
		debit.by_person = false;
		assert!(!charged_marked(&debit, &conflict));
	}

	#[test]
	fn amounts_go_both_ways_exactly() {
		for (m, s) in [(0, "0"), (10_000, "0.01"), (1_500_000, "1.5"), (-20_000, "-0.02"), (123_456_789, "123.456789")] {
			assert_eq!((usdt(m), micros(s).unwrap()), (s.to_owned(), m));
		}
		for bad in ["", ".5", "1.", "1.0000001", "1e3", "+1"] {
			assert!(micros(bad).is_err(), "{bad}");
		}
	}
}
