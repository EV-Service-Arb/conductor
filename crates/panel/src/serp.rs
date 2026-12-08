//! DataForSEO, which sells a rank scan of the Maps pack its SERPs. The conductor's own account (its
//! login and password are config), charged to the scan's person per SERP at `dataforseo.maps_serp`.

use zeroize::Zeroizing;

/// DataForSEO's API at `origin`: `https://api.dataforseo.com`, or its sandbox, which answers alike with
/// made-up places and bills nothing.
#[derive(Debug)]
pub struct DataForSeo {
	pub(crate) http: reqwest::Client,
	pub(crate) origin: String,
	/// `Basic …`.
	pub(crate) auth: Zeroizing<String>,
}

impl DataForSeo {
	pub fn try_new(origin: &str, login: &str, password: &str) -> eyre::Result<Self> {
		use base64::Engine;
		Ok(Self {
			http: reqwest::Client::builder().timeout(std::time::Duration::from_secs(120)).build()?,
			origin: origin.trim_end_matches('/').to_owned(),
			auth: Zeroizing::new(format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{login}:{password}")))),
		})
	}

	/// `url` (DataForSEO's own) asked at this origin.
	pub(crate) fn at(&self, url: &str) -> String {
		let path = url.strip_prefix("https://api.dataforseo.com").expect("a scan asks DataForSEO's API alone");
		format!("{}{path}", self.origin)
	}
}

/// Why a SERP was not bought.
#[derive(Debug, thiserror::Error)]
pub enum SerpError {
	/// The person's balance does not cover it.
	#[error("{0}")]
	Unpaid(String),
	/// DataForSEO refused this one task, and billed nothing for it.
	#[error("DataForSEO refused it: {0}")]
	Refused(String),
	/// The account, the request or the store failed: no SERP is bought until that is fixed.
	#[error(transparent)]
	Failed(#[from] eyre::Report),
}
