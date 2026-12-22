//! Google's side of a gmail's Business Profile connection: its OAuth client, the consent that
//! grants `business.manage` to it, and the Business Profile APIs it opens. A refusal is Google's
//! words, for the person; a failure to reach Google is an error.
//!
//! ```text
//! set client ─ a code exchange with no code: invalid_grant means Google knows the client
//! consent    ─ accounts.google.com, login_hint the gmail ─▶ redirect_uri?code&state
//! grant      ─ code ─▶ refresh token + id_token, whose email must be the gmail's
//! check      ─ refresh ─▶ access ─▶ accounts.list: 429 at 0 QPM until Google approves the project
//! watch      ─ accounts.list ▸ locations ▸ :getGoogleUpdated ▸ VoiceOfMerchantState ([`crate::watch`])
//! ```

use std::{collections::BTreeMap, time::Duration};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use eyre::WrapErr;
use serde::Deserialize;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::{
	gmbs::Field,
	watch::{Credentials, Held, Location, Profiles, Standing},
};

const AUTH: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN: &str = "https://oauth2.googleapis.com/token";
const ACCOUNTS: &str = "https://mybusinessaccountmanagement.googleapis.com/v1/accounts";
const INFORMATION: &str = "https://mybusinessbusinessinformation.googleapis.com/v1";
const VERIFICATIONS: &str = "https://mybusinessverifications.googleapis.com/v1";
/// What a location is read for: each field the watch compares, and its place.
const READ_MASK: &str = "name,title,storefrontAddress,phoneNumbers,websiteUri,regularHours,categories,profile,metadata,openInfo";
const SCOPE: &str = "openid email https://www.googleapis.com/auth/business.manage";

/// Google's Business Profile APIs, read with a gmail's grant.
pub struct BusinessProfile;

pub(crate) struct Client<'a> {
	pub id: &'a str,
	pub secret: &'a str,
}

#[derive(Deserialize)]
struct TokenError {
	error: String,
	error_description: Option<String>,
}
impl TokenError {
	fn said(self) -> String {
		match self.error_description {
			Some(d) => format!("{}: {d}", self.error),
			None => self.error,
		}
	}
}

#[derive(Deserialize)]
struct Tokens {
	access_token: String,
	refresh_token: Option<String>,
	id_token: Option<String>,
}

pub(crate) struct Granted {
	pub refresh: Zeroizing<String>,
	pub email: String,
}

fn http() -> eyre::Result<reqwest::Client> {
	reqwest::Client::builder().timeout(Duration::from_secs(20)).build().wrap_err("an HTTP client for Google's OAuth")
}

async fn token(form: &[(&str, &str)]) -> eyre::Result<Result<Tokens, String>> {
	let res = http()?.post(TOKEN).form(form).send().await.wrap_err("asking Google's token endpoint")?;
	if res.status().is_success() {
		return Ok(Ok(res.json().await.wrap_err("Google's token answer")?));
	}
	let status = res.status();
	let body = res.text().await.wrap_err("Google's token refusal")?;
	let e: TokenError = serde_json::from_str(&body).wrap_err_with(|| format!("Google's token refusal, {status}: {body}"))?;
	Ok(Err(e.said()))
}

/// Whether Google knows the client and its secret.
pub(crate) async fn probe(client: &Client<'_>, redirect_uri: &str) -> eyre::Result<Result<(), String>> {
	let form = [
		("grant_type", "authorization_code"),
		("code", "probe"),
		("client_id", client.id),
		("client_secret", client.secret),
		("redirect_uri", redirect_uri),
	];
	Ok(match token(&form).await? {
		Ok(_) => unreachable!("Google takes no code \"probe\""),
		Err(said) if said.starts_with("invalid_grant") => Ok(()),
		Err(said) => Err(said),
	})
}

//@codestyle::skip(swappable-args)
pub(crate) fn consent(client_id: &str, redirect_uri: &str, gmail: &str, state: &str) -> String {
	let mut url = url::Url::parse(AUTH).expect("a constant URL");
	url.query_pairs_mut()
		.append_pair("client_id", client_id)
		.append_pair("redirect_uri", redirect_uri)
		.append_pair("response_type", "code")
		.append_pair("scope", SCOPE)
		.append_pair("access_type", "offline")
		// a refresh token comes only with a consent shown
		.append_pair("prompt", "consent")
		.append_pair("login_hint", gmail)
		.append_pair("state", state);
	url.into()
}

//@codestyle::skip(swappable-args)
pub(crate) async fn exchange(client: &Client<'_>, code: &str, redirect_uri: &str) -> eyre::Result<Result<Granted, String>> {
	let form = [
		("grant_type", "authorization_code"),
		("code", code),
		("client_id", client.id),
		("client_secret", client.secret),
		("redirect_uri", redirect_uri),
	];
	let t = match token(&form).await? {
		Ok(t) => t,
		Err(said) => return Ok(Err(said)),
	};
	let refresh = t
		.refresh_token
		.ok_or_else(|| eyre::eyre!("Google granted with prompt=consent and access_type=offline, and sent no refresh token"))?;
	let id_token = t.id_token.ok_or_else(|| eyre::eyre!("Google granted the openid scope and sent no id_token"))?;
	// straight from the token endpoint over TLS: its signature need not be checked (OIDC Core 3.1.3.7)
	let payload = id_token.split('.').nth(1).ok_or_else(|| eyre::eyre!("an id_token without a payload"))?;
	#[derive(Deserialize)]
	struct Claims {
		email: String,
	}
	let claims: Claims = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).wrap_err("an id_token's payload")?).wrap_err("an id_token's claims")?;
	Ok(Ok(Granted {
		refresh: Zeroizing::new(refresh),
		email: claims.email,
	}))
}

async fn access(client: &Client<'_>, refresh: &str) -> eyre::Result<Result<Zeroizing<String>, String>> {
	let form = [
		("grant_type", "refresh_token"),
		("refresh_token", refresh),
		("client_id", client.id),
		("client_secret", client.secret),
	];
	Ok(token(&form).await?.map(|t| Zeroizing::new(t.access_token)))
}

/// What the Business Profile APIs answer the grant: `None` they opened.
pub(crate) async fn check(client: &Client<'_>, refresh: &str) -> eyre::Result<Option<String>> {
	let access = match access(client, refresh).await? {
		Ok(a) => a,
		Err(said) => return Ok(Some(said)),
	};
	let res = http()?.get(ACCOUNTS).bearer_auth(access.as_str()).send().await.wrap_err("asking the Business Profile APIs")?;
	if res.status().is_success() {
		return Ok(None);
	}
	Ok(Some(refused(res).await?))
}

/// What the Business Profile APIs said refusing.
async fn refused(res: reqwest::Response) -> eyre::Result<String> {
	let status = res.status();
	let body = res.text().await.wrap_err("the Business Profile APIs' refusal")?;
	#[derive(Deserialize)]
	struct Refusal {
		error: Said,
	}
	#[derive(Deserialize)]
	struct Said {
		message: String,
	}
	let r: Refusal = serde_json::from_str(&body).wrap_err_with(|| format!("the Business Profile APIs' refusal, {status}: {body}"))?;
	Ok(format!("{status}: {}", r.error.message))
}

impl Profiles for BusinessProfile {
	async fn locations(&self, grant: Credentials<'_>) -> eyre::Result<Result<Vec<Location>, String>> {
		let client = Client {
			id: grant.client_id,
			secret: grant.secret,
		};
		let access = match access(&client, grant.refresh).await? {
			Ok(a) => a,
			Err(said) => return Ok(Err(said)),
		};
		let get = async |url: String| -> eyre::Result<Result<Value, String>> {
			let res = http()?.get(&url).bearer_auth(access.as_str()).send().await.wrap_err_with(|| format!("asking {url}"))?;
			match res.status().is_success() {
				true => Ok(Ok(res.json().await.wrap_err_with(|| format!("the answer of {url}"))?)),
				false => Ok(Err(refused(res).await?)),
			}
		};
		let paged = async |url: &str, key: &str| -> eyre::Result<Result<Vec<Value>, String>> {
			let (mut all, mut token) = (Vec::new(), None::<String>);
			loop {
				let page = match &token {
					Some(t) => {
						let mut u = url::Url::parse(url).wrap_err_with(|| format!("{url} is a URL"))?;
						u.query_pairs_mut().append_pair("pageToken", t);
						u.to_string()
					}
					None => url.to_owned(),
				};
				let mut answer = match get(page).await? {
					Ok(a) => a,
					Err(said) => return Ok(Err(said)),
				};
				all.extend(
					answer
						.get_mut(key)
						.map(Value::take)
						.map(serde_json::from_value::<Vec<Value>>)
						.transpose()
						.wrap_err_with(|| format!("{url}'s {key}"))?
						.unwrap_or_default(),
				); // an empty page names no list
				token = answer.get("nextPageToken").and_then(Value::as_str).map(str::to_owned);
				if token.is_none() {
					return Ok(Ok(all));
				}
			}
		};
		let accounts = match paged(ACCOUNTS, "accounts").await? {
			Ok(a) => a,
			Err(said) => return Ok(Err(said)),
		};
		let mut out = Vec::new();
		for account in accounts {
			let account = account["name"].as_str().ok_or_else(|| eyre::eyre!("an account without a name: {account}"))?;
			let locations = match paged(&format!("{INFORMATION}/{account}/locations?readMask={READ_MASK}&pageSize=100"), "locations").await? {
				Ok(l) => l,
				Err(said) => return Ok(Err(said)),
			};
			for ours in locations {
				let Some(place_id) = ours["metadata"]["placeId"].as_str() else {
					continue; // not on Maps: no GBP of ours matches it
				};
				let name = ours["name"].as_str().ok_or_else(|| eyre::eyre!("a location without a name: {ours}"))?;
				let mut google = BTreeMap::new();
				let mut open = ours["openInfo"]["status"].clone();
				if ours["metadata"]["hasGoogleUpdated"].as_bool() == Some(true) {
					let updated = match get(format!("{INFORMATION}/{name}:getGoogleUpdated?readMask={READ_MASK}")).await? {
						Ok(u) => u,
						Err(said) => return Ok(Err(said)),
					};
					let mask = updated["diffMask"].as_str().ok_or_else(|| eyre::eyre!("{name}'s Google update without a diffMask: {updated}"))?;
					for path in mask.split(',').filter(|p| !p.is_empty()) {
						if path.starts_with("openInfo") {
							open = updated["location"]["openInfo"]["status"].clone(); // a standing, told as one
							continue;
						}
						let field = field_of(path).ok_or_else(|| eyre::eyre!("{name}'s Google update names {path}, a field not read"))?;
						google.insert(
							field,
							Held {
								ours: value_of(field, &ours)?,
								google: value_of(field, &updated["location"])?,
							},
						);
					}
				}
				let voice = match get(format!("{VERIFICATIONS}/{name}/VoiceOfMerchantState")).await? {
					Ok(v) => v,
					Err(said) => return Ok(Err(said)),
				};
				out.push(Location {
					place_id: place_id.to_owned(),
					google,
					standing: match (standing_of(&voice), open.as_str()) {
						(Standing::Live, Some("CLOSED_TEMPORARILY")) => Standing::ClosedTemporarily,
						(Standing::Live, Some("CLOSED_PERMANENTLY")) => Standing::ClosedPermanently,
						(s, _) => s,
					},
				});
			}
		}
		Ok(Ok(out))
	}
}

/// The field a location's field path is of.
fn field_of(path: &str) -> Option<Field> {
	Some(match path.split('.').next().expect("split yields one") {
		"title" => Field::Name,
		"categories" => match path {
			"categories.additionalCategories" => Field::Categories,
			_ => Field::Category,
		},
		"storefrontAddress" => Field::Address,
		"phoneNumbers" => Field::Phone,
		"websiteUri" => Field::Website,
		"regularHours" => Field::Hours,
		"profile" => Field::Description,
		_ => return None,
	})
}

/// `field` as the walk reads it off a location.
fn value_of(field: Field, l: &Value) -> eyre::Result<Value> {
	Ok(match field {
		Field::Name => l["title"].clone(),
		Field::Category => l["categories"]["primaryCategory"]["displayName"].clone(),
		Field::Categories => Value::Array(
			l["categories"]["additionalCategories"]
				.as_array()
				.into_iter()
				.flatten()
				.map(|c| c["displayName"].clone())
				.collect(),
		),
		Field::Address => {
			let a = &l["storefrontAddress"];
			let parts: Vec<&str> = a["addressLines"]
				.as_array()
				.into_iter()
				.flatten()
				.chain([&a["locality"], &a["administrativeArea"], &a["postalCode"]])
				.filter_map(Value::as_str)
				.filter(|s| !s.is_empty())
				.collect();
			match parts.is_empty() {
				true => Value::Null,
				false => json!(parts.join(", ")),
			}
		}
		Field::Phone => l["phoneNumbers"]["primaryPhone"].clone(),
		Field::Website => l["websiteUri"].clone(),
		Field::Hours => Value::Array(
			l["regularHours"]["periods"]
				.as_array()
				.into_iter()
				.flatten()
				.map(|p| {
					let at = |t: &Value| format!("{:02}:{:02}", t["hours"].as_u64().unwrap_or(0), t["minutes"].as_u64().unwrap_or(0)); // proto3 JSON leaves a zero out
					let day = p["openDay"].as_str().ok_or_else(|| eyre::eyre!("a period without its day: {p}"))?;
					Ok(json!(format!("{day} {}–{}", at(&p["openTime"]), at(&p["closeTime"]))))
				})
				.collect::<eyre::Result<_>>()?,
		),
		Field::Description => l["profile"]["description"].clone(),
		other => unreachable!("{other:?} is not read off a location"),
	})
}

/// Where a location stands, by its Voice of Merchant state.
fn standing_of(v: &Value) -> Standing {
	match v["complyWithGuidelines"]["recommendationReason"].as_str() {
		Some("BUSINESS_LOCATION_SUSPENDED") => return Standing::Suspended,
		Some("BUSINESS_LOCATION_DISABLED") => return Standing::Disabled,
		_ => {}
	}
	match () {
		() if v.get("resolveOwnershipConflict").is_some() => Standing::Conflict,
		() if v.get("waitForVoiceOfMerchant").is_some() || v["verify"]["hasPendingVerification"].as_bool() == Some(true) => Standing::Pending,
		() if v["hasVoiceOfMerchant"].as_bool() == Some(true) => Standing::Live,
		() => Standing::Unverified,
	}
}
