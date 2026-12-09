//! The Places API keys: a person's own first, in the order they were given, then the rotation's,
//! one an account, by the [`crate::Rank`] of its account. A key sits out while Google says it is
//! spent, and the next one is asked.

use std::{
	collections::HashMap,
	sync::Mutex,
	time::{Duration, SystemTime, UNIX_EPOCH},
};

pub use gmaps_scan_listing::Spent;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

/// Why a key is out of a buy.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
	/// Google said so in a refusal: no API key can read its quota ahead.
	Spent(Spent),
	/// Its account's free units of the SKU and its allowance this month are used: never sat out,
	/// only ranked out for a buy.
	Allowance,
}

impl std::fmt::Display for Out {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match self {
			Self::Spent(s) => write!(f, "{s}"),
			Self::Allowance => write!(f, "its account's free units and allowance this month are used"),
		}
	}
}

/// Whether Google takes a key it said is `spent` again by `now`: a quota's window over; billing, only once a
/// person fixed it, at restart.
fn back_by(spent: &Spent, now: SystemTime) -> bool {
	match spent {
		Spent::Quota { reset, .. } => now >= UNIX_EPOCH + Duration::from_secs(*reset),
		Spent::Billing => false,
	}
}

/// The rotation's keys, each on its account, and which of them sit out, and the own keys sitting
/// out (by digest: an own key is held only for the request that brings it).
pub struct Keys(Mutex<Held>);
impl Keys {
	/// The rotation, `(account, key)` in the order ties are broken in.
	pub fn new(keys: Vec<(String, String)>) -> Self {
		for (i, (account, k)) in keys.iter().enumerate() {
			assert!(keys[..i].iter().all(|(a, e)| e != k && a != account), "{account} or its Places key is listed twice");
		}
		Self(Mutex::new(Held {
			rotation: keys.into_iter().map(|(a, k)| (a, Zeroizing::new(k), None)).collect(),
			own: HashMap::new(),
		}))
	}

	pub(crate) fn is_empty(&self) -> bool {
		self.lock().rotation.is_empty()
	}

	/// The rotation's accounts, in its order.
	pub(crate) fn accounts(&self) -> Vec<String> {
		self.lock().rotation.iter().map(|(a, ..)| a.clone()).collect()
	}

	/// The first of `own` not sitting out and not `tried` (by this request: a window Google says
	/// is over already must not loop it).
	pub(crate) fn own(&self, own: &[Zeroizing<String>], tried: &[Zeroizing<String>]) -> Option<Zeroizing<String>> {
		let mut held = self.lock();
		let now = SystemTime::now();
		own.iter().filter(|k| !tried.contains(k)).find_map(|key| {
			let digest = digest(key);
			if held.own.get(&digest).is_some_and(|s| back_by(s, now)) {
				held.own.remove(&digest);
			}
			(!held.own.contains_key(&digest)).then(|| key.clone())
		})
	}

	/// The rotation's key `rank` (one standing per account, as [`Self::accounts`] lists them) puts
	/// first, ties to the earlier, not sitting out and not `tried`; else why each of `own` and the
	/// rotation is out.
	pub(crate) fn rotation(&self, own: &[Zeroizing<String>], tried: &[Zeroizing<String>], rank: &[Option<u8>]) -> Result<(String, Zeroizing<String>), Vec<Out>> {
		let mut held = self.lock();
		assert_eq!(rank.len(), held.rotation.len(), "a standing per account");
		let now = SystemTime::now();
		let mut best: Option<(u8, usize)> = None;
		for (i, ((_, key, out), r)) in held.rotation.iter_mut().zip(rank).enumerate() {
			if out.as_ref().is_some_and(|s| back_by(s, now)) {
				*out = None;
			}
			if let (None, Some(r), false) = (&out, r, tried.contains(key))
				&& best.is_none_or(|(b, _)| *r < b)
			{
				best = Some((*r, i));
			}
		}
		if let Some((_, i)) = best {
			let (account, key, _) = &held.rotation[i];
			return Ok((account.clone(), key.clone()));
		}
		let own_out = own.iter().filter_map(|k| held.own.get(&digest(k)).cloned().map(Out::Spent));
		let rotation_out = held.rotation.iter().zip(rank).filter_map(|((_, _, out), r)| match (out, r) {
			(Some(why), _) => Some(Out::Spent(why.clone())),
			(None, None) => Some(Out::Allowance),
			(None, Some(_)) => None,
		});
		Err(own_out.chain(rotation_out).collect())
	}

	pub(crate) fn sit_out(&self, key: &str, why: Spent) {
		let mut held = self.lock();
		tracing::warn!(key = %format!("…{}", tail(key)), "Places key spent: {why}");
		match held.rotation.iter_mut().find(|(_, k, _)| k.as_str() == key) {
			Some((_, _, out)) => *out = Some(why),
			None => {
				held.own.insert(digest(key), why);
			}
		}
	}

	/// Why `key`, an own key, sits out; `None` once Google takes it again.
	pub(crate) fn out(&self, key: &str) -> Option<Spent> {
		let mut held = self.lock();
		let digest = digest(key);
		if held.own.get(&digest).is_some_and(|s| back_by(s, SystemTime::now())) {
			held.own.remove(&digest);
		}
		held.own.get(&digest).cloned()
	}

	/// `key`, an own key, answered: back in at once.
	pub(crate) fn back(&self, key: &str) {
		self.lock().own.remove(&digest(key));
	}

	fn lock(&self) -> std::sync::MutexGuard<'_, Held> {
		self.0.lock().expect("never poisoned: no panic while held")
	}
}

struct Held {
	rotation: Vec<(String, Zeroizing<String>, Option<Spent>)>,
	own: HashMap<[u8; 32], Spent>,
}

fn digest(key: &str) -> [u8; 32] {
	Sha256::digest(key.as_bytes()).into()
}

/// A key's last four, what a person tells it by.
pub(crate) fn tail(key: &str) -> &str {
	&key[key.len().saturating_sub(4)..]
}

impl std::fmt::Debug for Keys {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		let held = self.lock();
		f.debug_struct("Keys")
			.field("rotation", &held.rotation.iter().map(|(a, _, out)| (a, out)).collect::<Vec<_>>())
			.field("own_out", &held.own.len())
			.finish()
	}
}
