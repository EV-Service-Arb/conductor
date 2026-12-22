//! Keywords worth a GBP's tracking, and how often each is searched: Google Ads' data, of whatever this
//! conductor attached (gmaps_scan_keywords), each ask charged to the caller as it is bought (none held is
//! asked again).
//!
//! ```text
//! POST /keywords/ideas ─── seeds (a category's terms) ─▶ ideas, each with why
//! POST /keywords/volumes ── terms ─▶ each term's monthly searches
//! ```
//! Both read Google Ads for a country, in its language; either answers only what is held unless it may buy.

use axum::{Json, extract::State, http::Method};
use ev_lib::api::{Body, JsonSchema, Refusal};
use gmaps_scan_core::keywords;
use sa_panel::bought::BuyError;
use sa_wire::{
	gbp::Country,
	prices::{KeywordsAsk, Payer, Spends, Wallet},
};
use serde::{Deserialize, Serialize};

use crate::{
	api::{ApiResult, Code},
	http::{ApiRoute, ApiState, USER},
	placement::connected,
	signin::Caller,
};

/// Of keywords_for_keywords' seeds.
const MAX_SEEDS: usize = 20;
/// Of search_volume's terms.
const MAX_TERMS: usize = 1000;
/// Ideas handed back, most searched first.
const IDEAS_KEPT: usize = 40;

#[derive(Clone, Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "KeywordsIn")]
pub(crate) struct KeywordsIn {
	/// Written in its language.
	keywords: Vec<String>,
	/// Where they are searched.
	country: Country,
	/// False: only what is held is answered, and nothing is charged.
	buy: bool,
}

/// A keyword and how often it is searched a month in its country; none where Google Ads gives none.
#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "KeywordVolume")]
pub(crate) struct VolumeDto {
	keyword: String,
	volume: Option<u64>,
	/// Advertisers' competition for it, 0–100.
	competition: Option<u8>,
}

#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "KeywordIdea")]
pub(crate) struct IdeaDto {
	#[serde(flatten)]
	of: VolumeDto,
	/// Why it is offered, as a person reads it.
	why: String,
}

#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "KeywordIdeas")]
pub(crate) struct IdeasDto {
	ideas: Vec<IdeaDto>,
	/// Tokens charged for them now; none when held already.
	charged: Option<i64>,
}

#[derive(Clone, Debug, JsonSchema, Serialize)]
#[schemars(rename = "KeywordVolumes")]
pub(crate) struct VolumesDto {
	volumes: Vec<VolumeDto>,
	charged: Option<i64>,
}

pub(crate) fn routes() -> Vec<ApiRoute> {
	use Method as M;
	vec![
		ApiRoute::new(M::POST, "/keywords/ideas", USER, keyword_ideas),
		ApiRoute::new(M::POST, "/keywords/volumes", USER, keyword_volumes),
	]
}

/// Keywords searched like the seeds (a category's terms, say) where `at` is, most searched first, each
/// with why; one ask, charged unless held.
///
/// 400 no seed, or more than 20; 404 not held, when it may not buy; 503 none answers keyword data here.
async fn keyword_ideas(Spends(caller, _): Spends<KeywordsAsk, Caller>, State(s): State<ApiState>, Body(b): Body<KeywordsIn>) -> ApiResult<Json<IdeasDto>> {
	if b.keywords.is_empty() || b.keywords.len() > MAX_SEEDS {
		return Err(Refusal::new(Code::BadRequest, format!("{} seeds: ideas grow from 1 to {MAX_SEEDS}", b.keywords.len())));
	}
	let ask = keywords::Ask::Ideas(terms(&b)?);
	let seeds = b.keywords;
	let (answer, charged) = answered(&s, caller.payer(), &ask, b.buy, "Keyword ideas").await?;
	let mut ideas: Vec<VolumeDto> = answer.into_iter().filter(|v| !seeds.iter().any(|x| x.eq_ignore_ascii_case(&v.keyword))).collect();
	ideas.sort_by(|a, b| b.volume.cmp(&a.volume).then_with(|| a.keyword.cmp(&b.keyword)));
	ideas.truncate(IDEAS_KEPT);
	let why = format!("Google Ads relates it to {}", seeds.join(", "));
	Ok(Json(IdeasDto {
		ideas: ideas.into_iter().map(|of| IdeaDto { of, why: why.clone() }).collect(),
		charged,
	}))
}

/// How often each keyword is searched a month in `country`; one ask, charged unless held.
///
/// 400 no keyword, or more than 1000; 404 not held, when it may not buy; 503 none answers keyword data here.
async fn keyword_volumes(Spends(caller, _): Spends<KeywordsAsk, Caller>, State(s): State<ApiState>, Body(b): Body<KeywordsIn>) -> ApiResult<Json<VolumesDto>> {
	if b.keywords.is_empty() || b.keywords.len() > MAX_TERMS {
		return Err(Refusal::new(Code::BadRequest, format!("{} keywords: a volume is asked of 1 to {MAX_TERMS}", b.keywords.len())));
	}
	let ask = keywords::Ask::Volumes(terms(&b)?);
	let (answer, charged) = answered(&s, caller.payer(), &ask, b.buy, "Keyword volumes").await?;
	Ok(Json(VolumesDto { volumes: answer, charged }))
}

/// `b`'s keywords as one ask, sorted and each once, so asking them again is the same ask.
fn terms(b: &KeywordsIn) -> ApiResult<keywords::Terms> {
	keywords::Terms::try_new(&b.keywords, b.country.as_str(), b.country.lang()).map_err(|e| Refusal::new(Code::BadRequest, e.0))
}

/// `ask` as held, else bought for `owner` when it may `buy`; with what was charged.
async fn answered(s: &ApiState, owner: Wallet, ask: &keywords::Ask, buy: bool, label: &str) -> ApiResult<(Vec<VolumeDto>, Option<i64>)> {
	let refused = |e| match e {
		BuyError::Unpaid(why) => Refusal::new(Code::Unaffordable, why),
		BuyError::Refused(why) => Refusal::new(Code::Conflict, why),
		BuyError::Run(why) => Refusal::new(Code::Unavailable, why),
		BuyError::Failed(e) => e.into(),
	};
	let (answer, charged) = match buy {
		true => {
			let source = connected(s)?
				.keywords
				.as_ref()
				.ok_or_else(|| Refusal::new(Code::Unavailable, "no keyword data source is configured on this server".to_owned()))?;
			s.sign_in.panel.keywords(source, owner, ask, label).await.map_err(refused)?
		}
		false => (
			s.sign_in
				.panel
				.held_keywords(ask)
				.await
				.map_err(refused)?
				.ok_or_else(|| Refusal::new(Code::NotFound, "not held: it is asked only when bought".to_owned()))?,
			None,
		),
	};
	let words: Vec<keywords::Keyword> = serde_json::from_value(answer).map_err(|e| eyre::eyre!("a keyword answer held is not one: {e}"))?;
	Ok((
		words
			.into_iter()
			.map(|k| VolumeDto {
				keyword: k.keyword,
				volume: k.volume,
				competition: k.competition,
			})
			.collect(),
		charged,
	))
}
