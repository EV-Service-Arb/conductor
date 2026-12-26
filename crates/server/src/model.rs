//! Whom an answer is asked of, through `ask_llm`: its asker's own models if they connected one, opened through
//! custody for that call, else the panel's, never one for the other; never the subject's while another acts in
//! their account; what each answer used; and what a person is told when none answers.

use std::{
	collections::HashMap,
	sync::{Arc, Mutex},
};

use ask_llm::{
	Attempt, Client, Conversation, Failure, Recoverable, Response, Role, Source, Step, Stop, ThinkingLevel, Unrecoverable, Usage, config::AppConfig, providers::claude::ClaudeModel,
};
use ev_lib::api::Refusal;
use jiff::{SignedDuration, Timestamp};
use sa_core::{
	prices::{Provider, Unpaid},
	usage::Bill,
};
use sa_panel::{
	Panel, Refused,
	own_models::{Own, Owned, Purpose},
	usage::Tab,
};
use sa_wire::prices::{Item, ModelTokens, Spender, Wallet};
use serde_json::{Map, Value, json};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
	api::{ApiResult, Code},
	claude::Connects,
};

/// How long a source whose account failed is not asked by mail, which asks every minute: each failure is
/// an event, and alerting keeps one open 15 min past its last.
const REST: SignedDuration = SignedDuration::from_mins(15);

/// What an answer may take, its thinking with it: a quote is charged at most it.
const ANSWER_TOKENS: usize = 8000;

/// Whose account failed, ours (`None`) or a person's, until it answers.
type Resting = HashMap<(Option<Uuid>, Provider), Rest>;

/// Every credential an older build stored under the data key alone, wrapped by custody, hourly until `shutdown`;
/// one opened before is wrapped then.
pub async fn wrap_own(panel: Panel, shutdown: tokio::sync::watch::Receiver<bool>) {
	crate::every(std::time::Duration::from_secs(3600), shutdown, "wrapping people's credentials", || async {
		let n = panel.wrap_own_models().await?;
		if n > 0 {
			tracing::info!(credentials = n, "people's credentials wrapped by custody");
		}
		Ok(())
	})
	.await;
}

/// Whose own models an answer may run on, and why they are opened.
#[derive(Clone, Copy, Debug)]
pub enum Asker {
	/// The person's own: a request of their session (`Answer`), or their mail (`Mail`).
	Own(Purpose),
	/// Another acting in their account: never on their models, the panel's charged to them.
	Acting,
}

/// Where [`Model`] reaches the providers.
pub struct Origins {
	/// `https://api.anthropic.com`.
	pub claude: String,
	/// `https://platform.claude.com`: where a code is exchanged.
	pub claude_sign_in: String,
	/// `https://api.openai.com`.
	pub openai: String,
}

/// The models, and the panel's own credentials with their providers, in the order they are asked.
#[derive(Clone)]
pub struct Model {
	pub(crate) connects: Connects,
	claude: String,
	openai: String,
	ours: Arc<Vec<(Provider, Zeroizing<String>)>>,
	resting: Arc<Mutex<Resting>>,
}
impl Model {
	pub fn new(Origins { claude, claude_sign_in, openai }: Origins, ours: Vec<(Provider, Zeroizing<String>)>) -> Self {
		Self {
			connects: Connects::new(claude_sign_in),
			claude,
			openai,
			ours: Arc::new(ours),
			resting: Arc::default(),
		}
	}

	/// The panel answers those who connected nothing of their own.
	pub fn has_ours(&self) -> bool {
		!self.ours.is_empty()
	}

	/// `user`'s own models, opened for this call, else the panel's; `Err`, why theirs do not open now.
	pub(crate) async fn chain<'a>(&'a self, panel: &'a Panel, user: Uuid, asker: Asker) -> eyre::Result<Result<Chain<'a>, String>> {
		let own = match asker {
			Asker::Own(purpose) => panel.own_models(user, purpose).await?,
			Asker::Acting => Owned::None,
		};
		let (bill, asked) = match own {
			Owned::Theirs(own) => (Bill::Theirs, own),
			Owned::None => (Bill::Ours, self.ours()),
			Owned::NotNow(why) => return Ok(Err(why)),
		};
		Ok(Ok(Chain {
			model: self,
			panel,
			user,
			bill,
			asked,
		}))
	}

	fn ours(&self) -> Vec<Own> {
		self.ours
			.iter()
			.map(|(provider, secret)| Own {
				provider: *provider,
				secret: secret.clone(),
				refused: false,
			})
			.collect()
	}

	/// Whether `user`'s answers run on their own models: nothing opened.
	pub(crate) async fn own(&self, panel: &Panel, user: Uuid, asker: Asker) -> eyre::Result<bool> {
		Ok(matches!(asker, Asker::Own(_)) && !panel.own_listed(user).await?.is_empty())
	}

	/// What an answer to `prompt` is charged at most, asked now, nothing opened; `Err`, why none would answer.
	pub(crate) async fn quote(&self, panel: &Panel, user: Uuid, asker: Asker, prompt: &[&str]) -> eyre::Result<Result<i64, String>> {
		if matches!(asker, Asker::Own(_)) {
			let listed = panel.own_listed(user).await?;
			if listed.iter().any(|(_, refused)| !refused) {
				return Ok(Ok(0));
			}
			if !listed.is_empty() {
				return Ok(Err(listed.iter().map(|(p, _)| said(*p, Bill::Theirs, &Why::Refused)).collect::<Vec<_>>().join(" ")));
			}
		}
		let chain = Chain {
			model: self,
			panel,
			user,
			bill: Bill::Ours,
			asked: self.ours(),
		};
		let awake = match chain.awake() {
			Ok(awake) => awake,
			Err(why) => return Ok(Err(why)),
		};
		let (prices, _) = panel.spending(user).await?;
		// summed over the chain: an answer empty or unusable is billed (`billed`) and the next model asked
		let used = awake.at_most(prompt.iter().map(|p| p.len()).sum()).concat();
		let per = used[0].0.per();
		assert!(used.iter().all(|(item, _)| item.per() == per), "a model's items are priced per the same units");
		let owed: i64 = used.iter().map(|(item, units)| prices[item] * units).sum();
		Ok(Ok((owed + per - 1).div_euclid(per)))
	}

	/// Whether `provider` answers on a person's `secret`; 400 it does not take it, 503 it does not answer now.
	pub(crate) async fn probe(&self, provider: Provider, secret: &str) -> ApiResult<()> {
		let client = Client::new(AppConfig::default())
			.unlogged()
			.fallback_chain([self.source(provider, secret, Bill::Theirs)])
			.max_tokens(1);
		let Err(e) = client.ask("hi").await else { return Ok(()) };
		let fell = tried(e)?;
		let failure = &fell.last().expect("one source is asked").failure;
		let why = Why::of(failure);
		match why {
			Why::Request(_) => Ok(()), // it answered, nothing of use
			Why::Refused => Err(Refusal::new(Code::BadRequest, format!("{provider} refuses it."))),
			Why::Credit => Err(Refusal::new(Code::BadRequest, format!("Its {provider} account is out of credit."))),
			Why::NoModel => Err(Refusal::new(Code::BadRequest, format!("Its {provider} account has no access to the model the panel asks."))),
			_ => Err(Refusal::new(Code::Unavailable, said(provider, Bill::Theirs, &why))),
		}
	}

	fn source(&self, provider: Provider, secret: &str, bill: Bill) -> Source {
		// a model put in another's place is another's price: its tool's, the admin's
		let source = match provider {
			Provider::Claude => Source::from(ClaudeModel::Opus5_5).at(&self.claude),
			Provider::OpenAi => Source::new(ask_llm::Provider::OpenAi, "gpt-5.6-terra").at(&self.openai),
		}
		.token(secret);
		match bill {
			Bill::Ours => source,
			Bill::Theirs => source.theirs(),
		}
	}

	fn resting(&self) -> std::sync::MutexGuard<'_, Resting> {
		self.resting.lock().expect("never poisoned: no panic while held")
	}
}

struct Rest {
	until: Timestamp,
	why: Why,
	/// It was told of, since it last answered, that ours is at its limit.
	limit_told: bool,
}

/// Who one answer is asked of, in order: the first step is the first's who gives it, and the rest of the answer theirs.
pub(crate) struct Chain<'a> {
	model: &'a Model,
	panel: &'a Panel,
	user: Uuid,
	pub(crate) bill: Bill,
	asked: Vec<Own>,
}
impl Chain<'_> {
	pub(crate) fn is_empty(&self) -> bool {
		self.asked.is_empty()
	}

	/// Those not refused and not resting, for what asks by itself; `Err`, why none is.
	pub(crate) fn awake(mut self) -> Result<Self, String> {
		if self.is_empty() {
			return Err("No model to ask: connect your own Claude or OpenAI.".to_owned());
		}
		let (now, whose, bill) = (Timestamp::now(), self.whose(), self.bill);
		let mut why = Vec::new();
		let resting = self.model.resting();
		self.asked.retain(|own| {
			let held = match resting.get(&(whose, own.provider)) {
				_ if own.refused => Some(said(own.provider, bill, &Why::Refused)),
				Some(r) if now < r.until => Some(said(own.provider, bill, &r.why)),
				_ => None,
			};
			let awake = held.is_none();
			why.extend(held);
			awake
		});
		drop(resting);
		match self.is_empty() {
			true => Err(self.told(why, true)),
			false => Ok(self),
		}
	}

	/// What each it asks uses at most of a prompt of `bytes` and an answer of [`ANSWER_TOKENS`].
	pub(crate) fn at_most(&self, bytes: usize) -> Vec<[(Item, i64); 4]> {
		// a token spans a byte at least
		let [read, answer] = [bytes, ANSWER_TOKENS].map(|n| i64::try_from(n).expect("a prompt fits an address space"));
		self.asked.iter().map(|a| a.provider.used([read, 0, 0, answer])).collect()
	}

	pub(crate) fn client(&self) -> Client {
		Client::new(AppConfig::default())
			.unlogged()
			.fallback_chain(self.asked.iter().map(|own| self.model.source(own.provider, &own.secret, self.bill)))
	}

	/// Who gave an answer's first `step`.
	pub(crate) fn provider(&self, step: &Step) -> Provider {
		self.asked[step.failed.len()].provider
	}

	/// `of` answered `by`: its tokens counted, on ours charged. Why no further round runs on ours.
	pub(crate) async fn used(&self, by: Spender<ModelTokens, Wallet>, of: Provider, answer: &Response, tab: Option<&mut Tab>) -> eyre::Result<Option<String>> {
		self.model.resting().remove(&(self.whose(), of));
		self.panel.model_used(by, &answer.model, of.used(counts(answer.usage)), tab, Timestamp::now()).await
	}

	/// What of it failed: what it was billed counted, a person's refused credential marked, an account that
	/// failed let rest, and what its asker is told.
	pub(crate) async fn failed(&self, by: Spender<ModelTokens, Wallet>, fell: &[Attempt], mut tab: Option<&mut Tab>) -> eyre::Result<Failed> {
		let now = Timestamp::now();
		let mut failed = Failed {
			said: String::new(),
			connect: false,
			request: false,
		};
		let mut why_not = Vec::new();
		for a in fell {
			let of = match a.provider {
				ask_llm::Provider::Claude => Provider::Claude,
				ask_llm::Provider::OpenAi => Provider::OpenAi,
				other => eyre::bail!("{other} was asked, and is none of ours"),
			};
			if let Some(usage) = billed(&a.failure) {
				self.panel.model_used(by, a.model, of.used(counts(usage)), tab.as_deref_mut(), now).await?;
			}
			let why = Why::of(&a.failure);
			if matches!((&why, self.bill), (Why::Refused, Bill::Theirs)) {
				self.panel.own_model_refused(self.user, of, format!("{of} no longer takes it: connect it again."), now).await?;
			}
			if matches!(why, Why::Unexpected) {
				crate::report(&eyre::eyre!("{of} `{}`: {}", a.model, a.failure), "a model failed unexpectedly");
			}
			failed.connect |= why.is_account();
			failed.request = matches!(why, Why::Request(_));
			why_not.push(said(of, self.bill, &why));
			if why.rests() {
				self.rest(of, why, now);
			}
		}
		failed.said = self.told(why_not, failed.connect);
		Ok(failed)
	}

	/// A limit of ours is the one account failure `ask_llm` does not tell as an error: told here, once until it answers.
	fn rest(&self, of: Provider, why: Why, now: Timestamp) {
		let limit = match (&why, self.bill) {
			(Why::Limit(resets), Bill::Ours) => Some(*resets),
			_ => None,
		};
		let mut resting = self.model.resting();
		let told = resting.remove(&(self.whose(), of)).is_some_and(|r| r.limit_told);
		let rest = Rest {
			until: now + REST,
			why,
			limit_told: told || limit.is_some(),
		};
		resting.insert((self.whose(), of), rest);
		drop(resting);
		if let Some(resets) = limit
			&& !told
		{
			tracing::error!(provider = %of, resets = resets.map(tracing::field::display), "the panel's model is at its limit");
		}
	}

	fn whose(&self) -> Option<Uuid> {
		match self.bill {
			Bill::Ours => None,
			Bill::Theirs => Some(self.user),
		}
	}

	fn told(&self, mut sentences: Vec<String>, connect: bool) -> String {
		if connect && self.bill == Bill::Ours {
			sentences.push("Connect your own Claude or OpenAI and it costs nothing here.".to_owned());
		}
		sentences.join(" ")
	}
}

/// None answered.
pub(crate) struct Failed {
	/// What its asker is told.
	pub(crate) said: String,
	/// Connecting their own, or again, is what helps.
	pub(crate) connect: bool,
	/// Of what was asked, not of who was.
	pub(crate) request: bool,
}

/// Why one did not answer.
enum Why {
	/// Until then, if told.
	Limit(Option<Timestamp>),
	Credit,
	Refused,
	NoModel,
	Region,
	Busy,
	/// What was asked: no other time, and perhaps no other model, answers it.
	Request(&'static str),
	Unexpected,
}
impl Why {
	fn of(failure: &Failure) -> Self {
		match failure {
			Failure::Recoverable(Recoverable::LimitReached { resets, .. }) => Self::Limit(resets.and_then(|t| Timestamp::try_from(t).ok())), // past what a date holds is not told
			Failure::Recoverable(_) => Self::Busy,
			Failure::Unrecoverable(u) => match u {
				Unrecoverable::Auth { .. } => Self::Refused,
				Unrecoverable::Quota { .. } => Self::Credit,
				Unrecoverable::ModelUnavailable { .. } => Self::NoModel,
				Unrecoverable::GeoBlocked { .. } => Self::Region,
				Unrecoverable::ContextLength { .. } => Self::Request("this conversation is longer than it reads: start a new one"),
				Unrecoverable::Other { status: 400, .. } => Self::Request("it does not take this"),
				Unrecoverable::Refused { .. } => Self::Request("it declined to answer this"),
				Unrecoverable::Empty { .. } => Self::Request("it wrote nothing"),
				Unrecoverable::Unusable { .. } => Self::Request("what it wrote does not read"),
				_ => Self::Unexpected,
			},
		}
	}

	fn is_account(&self) -> bool {
		matches!(self, Self::Limit(_) | Self::Credit | Self::Refused | Self::NoModel)
	}

	/// Asked again at once, it would fail the same and be told of again.
	fn rests(&self) -> bool {
		!matches!(self, Self::Busy | Self::Request(_))
	}
}

/// One sentence, to whom it was asked for: the provider's own words are in the logs.
fn said(of: Provider, bill: Bill, why: &Why) -> String {
	let until = |resets: &Option<Timestamp>| resets.map(|t| format!(" until {}", t.strftime("%b %-d, %H:%M UTC"))).unwrap_or_default(); // not told when
	match (bill, why) {
		(Bill::Ours, Why::Limit(resets)) => format!("The panel's {of} credits have run out{}.", until(resets)),
		(Bill::Theirs, Why::Limit(resets)) => format!("Your {of} account is at its limit{}.", until(resets)),
		(Bill::Ours, Why::Credit) => format!("The panel's {of} credits have run out."),
		(Bill::Theirs, Why::Credit) => format!("Your {of} account is out of credit: add some there, or disconnect it to ask on the panel's."),
		(Bill::Ours, Why::Refused) => format!("The panel's {of} connection is refused, and we have been told."),
		(Bill::Theirs, Why::Refused) => format!("Your {of} connection was refused: reconnect it, or disconnect it to ask on the panel's."),
		(Bill::Ours, Why::NoModel) => format!("{of} no longer serves the model the panel asks, and we have been told."),
		(Bill::Theirs, Why::NoModel) => format!("Your {of} account has no access to the model asked of it: grant it there, or disconnect it to ask on the panel's."),
		(Bill::Ours, Why::Region) => format!("{of} does not serve where the panel runs, and we have been told."),
		(Bill::Theirs, Why::Region) => format!("{of} does not serve where the panel runs: disconnect it to ask on the panel's."),
		(_, Why::Busy) => format!("{of} is not answering now: try again in a minute."),
		(_, Why::Request(why)) => format!("{of} did not answer: {why}."),
		(_, Why::Unexpected) => format!("{of} failed in a way we did not expect, and we have been told."),
	}
}

/// What a failure was billed all the same.
pub(crate) fn billed(failure: &Failure) -> Option<Usage> {
	match failure {
		Failure::Unrecoverable(Unrecoverable::Empty { usage, .. } | Unrecoverable::Unusable { usage, .. }) => Some(*usage),
		_ => None,
	}
}

/// Input, cache write, cache read, output.
pub(crate) fn counts(usage: Usage) -> [i64; 4] {
	[usage.input, usage.cache_write, usage.cached_input, usage.output].map(i64::from)
}

/// Why the model did not answer.
pub(crate) enum Unanswered {
	/// Not now: none to ask, tokens closed, none reached. Nothing of what was asked is at fault.
	Stuck(String),
	/// What they hold does not cover it, or SA may not charge it.
	Unpaid(Unpaid),
	/// It answered nothing that reads.
	Unread(String),
	Internal(eyre::Report),
}

impl From<eyre::Report> for Unanswered {
	fn from(e: eyre::Report) -> Self {
		Self::Internal(e)
	}
}

/// What to ask of the model.
pub(crate) struct Asked<'a> {
	/// Whose own models it may run on.
	pub(crate) on: Asker,
	/// Its charges' key and label in the ledger.
	pub(crate) key: String,
	pub(crate) label: &'static str,
	pub(crate) effort: ThinkingLevel,
	/// Its instructions.
	pub(crate) system: String,
	pub(crate) said: String,
	/// Its answer's.
	pub(crate) shape: &'a [(&'static str, Value)],
}

/// The model's answer, of `a.shape`, on `by`'s own models, else the panel's, charged to them.
// structured outputs: the model refuses a forced tool
pub(crate) async fn answered<T: serde::de::DeserializeOwned>(panel: &Panel, model: &Model, by: Spender<ModelTokens, Wallet>, a: Asked<'_>) -> Result<T, Unanswered> {
	let chain = model.chain(panel, by.user().user, a.on).await?.map_err(Unanswered::Stuck)?.awake().map_err(Unanswered::Stuck)?;
	let mut tab = match chain.bill {
		Bill::Theirs => None,
		Bill::Ours => {
			let most = chain.at_most(a.system.len() + a.said.len());
			Some(panel.model_tab(by, &a.key, a.label, &most, Timestamp::now()).await?.map_err(|refused| match refused {
				Refused::Unaffordable(unpaid) => Unanswered::Unpaid(unpaid),
				other => Unanswered::Stuck(other.to_string()),
			})?)
		}
	};
	let mut asked = Conversation::new_with_system(a.system);
	asked.add(Role::User, a.said);
	let schema = json!({
		"type": "object",
		"properties": a.shape.iter().map(|(name, of)| ((*name).to_owned(), of.clone())).collect::<Map<_, _>>(), // in their order: the model writes them so
		"required": a.shape.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
		"additionalProperties": false,
	});
	// a step, not a conversation: it says who answered, and what failed before
	let step = match chain.client().max_tokens(ANSWER_TOKENS).thinking(a.effort).json_schema(schema).step(&asked, &[]).await {
		Ok(step) => step,
		Err(e) => {
			let failed = chain.failed(by, &tried(e)?, tab.as_mut()).await?;
			return Err(match failed.request {
				true => Unanswered::Unread(failed.said),
				false => Unanswered::Stuck(failed.said),
			});
		}
	};
	chain.failed(by, &step.failed, tab.as_mut()).await?;
	chain.used(by, chain.provider(&step), &step, tab.as_mut()).await?;
	match &step.stop {
		Stop::End => {}
		Stop::MaxTokens => return Err(Unanswered::Unread("the model's answer was cut short".to_owned())),
		Stop::Refused => return Err(Unanswered::Unread("the model declined".to_owned())),
		_ => return Err(Unanswered::Unread("the model asked for what it was not given".to_owned())),
	}
	serde_json::from_str(&step.text).map_err(|e| Unanswered::Unread(format!("the model's answer does not read: {e}")))
}

/// What others wrote, as it stands in a prompt: it closes no tag of ours, nor opens one.
pub(crate) fn data(s: &str) -> String {
	s.replace('<', "&lt;")
}

/// Who was asked and why each did not answer; `Err`, nobody was.
pub(crate) fn tried(e: ask_llm::Error) -> eyre::Result<Vec<Attempt>> {
	match e {
		ask_llm::Error::Recoverable(e) | ask_llm::Error::Unrecoverable(e) => Ok(e.attempts),
		ask_llm::Error::Interrupted(i) => Ok(vec![i.attempt]),
		e => Err(eyre::eyre!(e)),
	}
}
