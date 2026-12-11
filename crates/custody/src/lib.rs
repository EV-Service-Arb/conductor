//! Custody (docs/ARCHITECTURE.md, Custody): the key a person's model credentials are wrapped under, which the
//! conductor never holds. It wraps a credential's own key (a DEK) and unwraps it for one call, bound to whose
//! credential it is; it never sees a credential. Cloud Run checks the caller's ID token and that it may invoke;
//! custody then holds it to the one caller it serves, the conductor's federated identity. Each unwrap is capped
//! and written to the audit log.

use std::{
	collections::HashMap,
	sync::{Arc, Mutex},
};

use axum::{
	Json, Router,
	extract::{Request, State},
	http::{StatusCode, header},
	middleware::{self, Next},
	response::{IntoResponse, Response},
	routing::{get, post},
};
use base64::{
	Engine,
	prelude::{BASE64_STANDARD, BASE64_URL_SAFE_NO_PAD},
};
use jiff::Timestamp;
use sa_wire::custody::{Dek, Of, Purpose, Unwrap, Wrap, Wrapped};
use uuid::Uuid;
use zeroize::Zeroizing;

mod kek;
pub use kek::{Kek, Kms};

/// Unwraps a minute, per person and purpose: past what a person's own work asks, short of a sweep of everyone's.
const PER_PERSON: u32 = 120;
/// Unwraps a minute, everyone's together.
const ALL: u32 = 1200;

type Refused = (StatusCode, &'static str);

#[derive(Clone)]
pub struct Custody {
	kek: Arc<Kek>,
	/// The one service account it answers, by email; `None`: development's, on loopback, answering anyone.
	caller: Option<Arc<str>>,
	caps: Arc<Mutex<Caps>>,
}
impl Custody {
	pub fn new(kek: Kek, caller: Option<String>) -> Self {
		Self {
			kek: Arc::new(kek),
			caller: caller.map(Into::into),
			caps: Arc::default(),
		}
	}
}

pub fn router(custody: Custody) -> Router {
	Router::new()
		.route("/health", get(|| async { "ok" }))
		.route("/wrap", post(wrap))
		.route("/unwrap", post(unwrap))
		.layer(middleware::from_fn_with_state(custody.clone(), only_its_caller))
		.with_state(custody)
}

/// Cloud Run verified the ID token before it got here, and that its caller may invoke custody: whoever else
/// may invoke in the project is refused here.
async fn only_its_caller(State(c): State<Custody>, req: Request, next: Next) -> Response {
	let Some(caller) = &c.caller else { return next.run(req).await };
	let email = req
		.headers()
		.get(header::AUTHORIZATION)
		.and_then(|v| v.to_str().ok())
		.and_then(|v| v.strip_prefix("Bearer "))
		.and_then(|jwt| jwt.split('.').nth(1))
		.and_then(|claims| BASE64_URL_SAFE_NO_PAD.decode(claims).ok())
		.and_then(|claims| serde_json::from_slice::<serde_json::Value>(&claims).ok())
		.and_then(|claims| claims["email"].as_str().map(str::to_owned)); // anything short of an email is no caller
	if email.as_deref() != Some(&**caller) {
		println!(
			"{}",
			serde_json::json!({ "severity": "ERROR", "audit": "caller", "caller": email, "outcome": "refused: not the conductor" })
		);
		return (StatusCode::FORBIDDEN, "not custody's caller").into_response();
	}
	next.run(req).await
}

#[derive(Default)]
struct Caps {
	minute: i64,
	all: u32,
	each: HashMap<(Uuid, Purpose), u32>,
}
impl Caps {
	/// Counts one; `false` past a cap.
	fn take(&mut self, now: Timestamp, who: (Uuid, Purpose)) -> bool {
		let minute = now.as_second().div_euclid(60);
		if minute != self.minute {
			*self = Self { minute, ..Self::default() };
		}
		let each = self.each.entry(who).or_default();
		if self.all >= ALL || *each >= PER_PERSON {
			return false;
		}
		self.all += 1;
		*each += 1;
		true
	}
}

async fn wrap(State(c): State<Custody>, Json(w): Json<Wrap>) -> Result<Json<Wrapped>, Refused> {
	let dek = Zeroizing::new(BASE64_STANDARD.decode(&w.dek).map_err(|_| (StatusCode::BAD_REQUEST, "dek is not base64"))?);
	if dek.len() != 32 {
		return Err((StatusCode::BAD_REQUEST, "a dek is 32 bytes"));
	}
	let wrapped = c.kek.wrap(&w.of, &dek).await.map_err(|e| failed(&e, "wrap", &w.of, None, None))?;
	audit("NOTICE", "wrap", &w.of, None, None, "wrapped");
	Ok(Json(Wrapped {
		wrapped: BASE64_STANDARD.encode(wrapped),
	}))
}

async fn unwrap(State(c): State<Custody>, Json(u): Json<Unwrap>) -> Result<Json<Dek>, Refused> {
	let taken = c.caps.lock().expect("never poisoned: no panic while held").take(Timestamp::now(), (u.of.user, u.purpose));
	if !taken {
		audit("ERROR", "unwrap", &u.of, Some(u.purpose), Some(u.request), "refused: past its cap");
		return Err((StatusCode::TOO_MANY_REQUESTS, "past its cap"));
	}
	let wrapped = BASE64_STANDARD.decode(&u.wrapped).map_err(|_| (StatusCode::BAD_REQUEST, "wrapped is not base64"))?;
	let dek = match c.kek.unwrap(&u.of, &wrapped).await {
		Ok(Some(dek)) => dek,
		Ok(None) => {
			audit("ERROR", "unwrap", &u.of, Some(u.purpose), Some(u.request), "refused: not wrapped for this person and credential");
			return Err((StatusCode::BAD_REQUEST, "not wrapped for this person and credential"));
		}
		Err(e) => return Err(failed(&e, "unwrap", &u.of, Some(u.purpose), Some(u.request))),
	};
	audit("NOTICE", "unwrap", &u.of, Some(u.purpose), Some(u.request), "unwrapped");
	Ok(Json(Dek {
		dek: BASE64_STANDARD.encode(dek.as_slice()),
	}))
}

fn failed(e: &eyre::Report, op: &str, of: &Of, purpose: Option<Purpose>, request: Option<Uuid>) -> Refused {
	tracing::error!(error = format!("{e:#}"), "{op} failed");
	audit("ERROR", op, of, purpose, request, "failed");
	(StatusCode::SERVICE_UNAVAILABLE, "the key did not answer")
}

/// A line of the audit log: Cloud Run hands stdout's JSON lines to Cloud Logging as they are, by severity.
//@codestyle::skip(swappable-args)
fn audit(severity: &str, op: &str, of: &Of, purpose: Option<Purpose>, request: Option<Uuid>, outcome: &str) {
	let line = serde_json::json!({
		"severity": severity,
		"audit": op,
		"user": of.user,
		"credential": of.credential,
		"purpose": purpose,
		"request": request,
		"outcome": outcome,
	});
	println!("{line}");
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn caps() {
		let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
		let t = Timestamp::from_second(600).unwrap();
		let mut caps = Caps::default();
		for _ in 0..PER_PERSON {
			assert!(caps.take(t, (a, Purpose::Mail)));
		}
		assert!(!caps.take(t, (a, Purpose::Mail)), "a person's cap");
		assert!(caps.take(t, (a, Purpose::Answer)), "per purpose");
		assert!(caps.take(t, (b, Purpose::Mail)), "per person");
		assert!(caps.take(Timestamp::from_second(660).unwrap(), (a, Purpose::Mail)), "a new minute");
	}
}
