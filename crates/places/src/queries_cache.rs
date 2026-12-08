//! The queries cache: what was paid for a Places query, kept by the conductor
//! (`sa_core::queries_cache`). One answer per query, so none is bought twice; refusals are never kept.

use std::{future::Future, pin::Pin};

use jiff::Timestamp;
use sa_core::queries_cache::{Claim, Key, Put, Scheme, Stored};

use crate::Error;

pub type Pending<'a, T> = Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

/// The cache as `sa_places` asks it.
pub trait QueriesCache: Send + Sync + std::fmt::Debug {
	fn get(&self, scheme: Scheme, key: Key) -> Pending<'_, Option<Stored>>;
	fn claim(&self, scheme: Scheme, key: Key, fresh_since: Option<Timestamp>) -> Pending<'_, Claim>;
	fn put(&self, scheme: Scheme, key: Key, put: Put) -> Pending<'_, ()>;
	/// The claim given up: the buy failed, and nothing is kept.
	fn release(&self, scheme: Scheme, key: Key) -> Pending<'_, ()>;
}

/// A query as the cache tells it from another: the field mask changes the answer's shape.
pub struct Request<'a> {
	pub method: &'a str,
	pub url: &'a str,
	pub mask: &'a str,
	pub body: &'a str,
	/// Whose key it is: [`Scheme::Gop`] for a search of a study's.
	pub scheme: Scheme,
	/// How Google bills it; not part of the key, the mask decides it.
	pub sku: sa_wire::prices::PlacesRequest,
	/// What it asks about, as a person reads it: a place id, a search's text.
	pub subject: &'a str,
}

impl Request<'_> {
	/// What the key is the digest of, kept with the answer.
	pub fn preimage(&self) -> String {
		match self.scheme {
			Scheme::Places => format!("{}\n{}\n{}\n{}", self.method, self.url, self.mask, self.body),
			// keyed by Google's URL, whichever this one is: a stub's, at `…/v1/places` too, stands in for it
			Scheme::Gop => {
				let (_, path) = self.url.split_once("/v1/places").expect("Places is asked under …/v1/places");
				sa_core::queries_cache::gop(&format!("{}{path}", crate::GOOGLE), self.body)
			}
		}
	}

	pub fn key(&self) -> Key {
		Key::of(&self.preimage())
	}
}
