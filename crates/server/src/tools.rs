//! The operations as an agent reaches them: `search` finds them by what they do, the tool of
//! each one's [`Class`] (`read`, `write`, `spend`, `delete`, `send`) runs it as its caller, through the same `/api/v1` gate a browser's request takes — sections, freshness and
//! the live bus apply as to a click. Nothing here makes a [`crate::signin::Caller`].

use std::sync::{Arc, OnceLock};

use axum::{
	Router,
	body::{Body, to_bytes},
	extract::{OriginalUri, State},
	http::{HeaderMap, HeaderValue, Method, Request, Uri, header, request, uri::PathAndQuery},
	middleware::Next,
	response::{IntoResponse, Response},
};
use ev_lib::api::{
	JsonSchema, Refusal,
	openapi::{Operation, ReferenceOr},
};
use jiff::Timestamp;
use sa_core::notify::one_line;
use sa_panel::{
	Panel,
	held::{Confirmed, Hold},
};
use sa_sandbox::{Answer, Call};
use sa_wire::{
	agent::Approval,
	prices::{Item, Start},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use strum::VariantArray as _;
use tower::ServiceExt;
use uuid::Uuid;

use crate::{
	api::Code,
	catalog::{Catalog, scalar},
	execute::{CellState, Key, Sandbox, Told},
};

/// The most operations one search answers whole.
const FOUND: usize = 8;
/// The most of an answer an agent is handed back.
pub(crate) const ANSWER: usize = 1 << 20;

/// The tools every agent has, whatever the catalog holds: an operation's own tool may not take their names.
pub(crate) const BUILT_IN: [&str; 10] = ["search", "read", "write", "spend", "delete", "send", "open", "run", "execute", "poll"];

/// The id a bearer's call was held under, answered with it and sent again with the same request once its person ran it.
pub(crate) const CONFIRMATION: &str = "x-sa-confirmation";

/// The most a call a level may hold sends.
const HELD_BODY: usize = 2 << 20;

/// The most of a held call's body its person is shown.
const BODY_SHOWN: usize = 600;

#[derive(Clone)]
pub struct Tools {
	catalog: Catalog,
	/// The whole app, set once it is built: a call goes through it as a request would.
	app: Arc<OnceLock<Router>>,
	/// Where `execute` runs.
	sandbox: Sandbox,
}
impl Tools {
	pub(crate) fn new(catalog: Catalog, sandbox: Sandbox) -> Self {
		Self {
			catalog,
			app: Arc::new(OnceLock::new()),
			sandbox,
		}
	}

	pub(crate) fn sandbox(&self) -> &Sandbox {
		&self.sandbox
	}

	pub(crate) fn serve(&self, app: Router) {
		assert!(self.app.set(app).is_ok(), "the app is built once");
	}

	/// Each operation's path, method and itself.
	fn operations(&self) -> Vec<(String, String, Operation)> {
		self.catalog.document().operations().map(|(p, m, op)| (p.to_owned(), m.to_owned(), op.clone())).collect()
	}

	/// What `approval` makes of `call`, as every way an agent calls holds it; refused when it names no operation.
	pub(crate) fn gate(&self, call: &Call, approval: Approval) -> Result<Gate, String> {
		let hints = self
			.operations()
			.into_iter()
			.find(|(_, _, op)| op.operation_id.as_deref() == Some(call.operation.as_str()))
			.map(|(_, method, op)| hints(&method, &op))
			.ok_or_else(|| format!("no operation {:?}: search for one", call.operation))?;
		Ok(if hints.tool.held_by(approval) {
			Gate::Held
		} else if hints.tool.held_by(Approval::Ask) {
			Gate::OnItsOwn
		} else {
			Gate::Runs
		})
	}

	/// That `call` is of `tool`'s class, else what the agent is told: the tool that runs it.
	pub(crate) fn of_class(&self, tool: Class, call: &Call) -> Result<(), String> {
		let class = self
			.operations()
			.into_iter()
			.find(|(_, _, op)| op.operation_id.as_deref() == Some(call.operation.as_str()))
			.map(|(_, method, op)| hints(&method, &op).tool)
			.ok_or_else(|| format!("no operation {:?}: search for one", call.operation))?;
		match class == tool {
			true => Ok(()),
			false => Err(format!("{} is run with `{}`, not `{}`", call.operation, <&str>::from(class), <&str>::from(tool))),
		}
	}

	/// The operations matching `query` best, and the schemas they name; `may` says which the
	/// caller's permissions open. An empty query lists them all, briefly.
	pub fn search(&self, query: &str, may: impl Fn(Option<&str>) -> bool) -> Value {
		let operations = self.operations();
		let open = operations
			.iter()
			.filter(|(_, _, op)| may(op.extensions.get("x-permission").and_then(Value::as_str)))
			.map(|(p, m, op)| (p.as_str(), m.as_str(), op));
		let words: Vec<String> = query.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(str::to_lowercase).collect();
		if words.is_empty() {
			let all: Vec<Value> = open
				.map(|(path, method, op)| serde_json::json!({ "id": op.operation_id, "method": method.to_uppercase(), "path": path, "summary": op.summary }))
				.collect();
			return Value::Array(all);
		}
		let mut scored: Vec<(usize, Found)> = open
			.filter_map(|(path, method, op)| {
				let hay = format!(
					"{} {} {} {path} {}",
					op.operation_id.as_deref().unwrap_or_default().replace('_', " "),
					op.summary.as_deref().unwrap_or_default(),
					op.description.as_deref().unwrap_or_default(),
					op.tags.join(" ")
				)
				.to_lowercase();
				let score = words.iter().filter(|w| hay.contains(w.as_str())).count();
				(score > 0).then(|| {
					let body = op.request_body.as_ref().map(|b| match b {
						ReferenceOr::Item(b) => b.content.get("application/json").and_then(|m| m.schema.as_ref()).map_or_else(
							|| Value::String(b.content.keys().cloned().collect::<Vec<_>>().join(", ")),
							|s| serde_json::to_value(&s.json_schema).expect("a schema serializes"),
						),
						ReferenceOr::Reference { .. } => unreachable!("the document inlines request bodies"),
					});
					(
						score,
						Found {
							id: op.operation_id.clone().expect("every operation has an id"),
							method: method.to_uppercase(),
							path: path.to_owned(),
							summary: op.summary.clone(),
							description: op.description.clone(),
							hints: hints(method, op),
							parameters: serde_json::to_value(&op.parameters).expect("parameters serialize"),
							body,
						},
					)
				})
			})
			.collect();
		scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
		let found: Vec<Found> = scored.into_iter().take(FOUND).map(|(_, f)| f).collect();
		let schemas = self.schemas(&serde_json::to_value(&found).expect("found serializes"));
		serde_json::json!({ "operations": found, "schemas": schemas })
	}

	/// The component schemas `v` names, and those they name.
	fn schemas(&self, v: &Value) -> Map<String, Value> {
		let doc = self.catalog.document();
		let components = &doc.components.as_ref().expect("the document has components").schemas;
		let mut todo = Vec::new();
		refs(v, &mut todo);
		let mut out = Map::new();
		while let Some(name) = todo.pop() {
			if out.contains_key(&name) {
				continue;
			}
			let schema = serde_json::to_value(&components[&name].json_schema).expect("a schema serializes");
			refs(&schema, &mut todo);
			out.insert(name, schema);
		}
		out
	}

	/// Runs `call` with `credentials` (the caller's session cookie and CSRF header, or their bearer)
	/// through the app, as `start`ed. Refused before the app sees it: an unknown operation, a path
	/// parameter missing.
	pub async fn call(&self, credentials: &HeaderMap, call: Call, via: Via) -> Result<Answer, String> {
		let (method, mut uri) = self.catalog.resolve(&call.operation, &call.path.unwrap_or_default())?;
		if let Some(query) = call.query.filter(|q| !q.is_empty()) {
			let mut q = url::form_urlencoded::Serializer::new(String::new());
			for (k, v) in &query {
				q.append_pair(k, &scalar(v));
			}
			uri.push('?');
			uri.push_str(&q.finish());
		}
		let mut req = Request::builder().method(method).uri(uri);
		match via {
			Via::Agent(start) => req = req.extension(Agent(start)),
			Via::Gate(Some(id)) => req = req.header(CONFIRMATION, id.to_string()),
			Via::Gate(None) => {}
		}
		let body = match call.body {
			Some(b) => {
				req = req.header(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
				Body::from(b.to_string())
			}
			None => Body::empty(),
		};
		let res = self.send(credentials, req, body).await;
		let status = res.status().as_u16();
		let held = res.headers().get(CONFIRMATION).map(|id| id.to_str().expect("bind answers a UUID").to_owned());
		let kind = res.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned(); // none: an empty answer, below
		let bytes = to_bytes(res.into_body(), ANSWER)
			.await
			.map_err(|e| format!("the answer broke off or ran past {ANSWER} bytes: {e}"))?;
		let body = match kind.split(';').next().unwrap_or_default().trim() {
			_ if bytes.is_empty() => Value::Null,
			"application/json" => serde_json::from_slice(&bytes).map_err(|e| format!("{} answered JSON that does not parse: {e}", call.operation))?,
			text if text.starts_with("text/") => Value::String(String::from_utf8(bytes.to_vec()).map_err(|_| format!("{} answered text that is not UTF-8", call.operation))?),
			other => return Err(format!("{} answered {other:?}, which an agent does not read", call.operation)),
		};
		let body = match (held, body) {
			(Some(id), Value::Object(mut refused)) => {
				refused.insert("confirmation".to_owned(), Value::String(id));
				Value::Object(refused)
			}
			(_, body) => body,
		};
		Ok(Answer { status, body })
	}

	/// `req` through the app as the caller `credentials` names (their session cookie and CSRF
	/// header, or their bearer), as their own request would go.
	pub(crate) async fn send(&self, credentials: &HeaderMap, mut req: request::Builder, body: Body) -> Response {
		for (name, v) in &credentials_of(credentials) {
			req = req.header(name, v);
		}
		let app = self.app.get().expect("calls come after the app is built").clone();
		app.oneshot(req.body(body).expect("a request from parts that parsed")).await.expect("the router is infallible")
	}

	/// Runs `code` as a cell of `key`'s session, as the caller `credentials` names, its calls held as
	/// `approval` holds them: what the agent is told of it.
	pub(crate) async fn execute(&self, key: Key, credentials: &HeaderMap, code: String, approval: Approval, pause: bool) -> Result<Told, String> {
		self.sandbox.execute(self, key, credentials_of(credentials), code, approval, pause).await
	}

	/// Cell `cell` of `key`'s session, past what was told of it.
	pub(crate) async fn poll(&self, key: Key, credentials: &HeaderMap, cell: usize, until: sa_sandbox::Until) -> Result<Told, String> {
		self.sandbox.poll(key, credentials_of(credentials), cell, until).await
	}

	/// A cell as the agent reads it: a paused one's call as its proposal.
	pub(crate) fn told(&self, told: &Told) -> Value {
		let mut v = serde_json::to_value(told).expect("a cell serializes");
		if let CellState::Paused(call) = &told.state {
			v["state"] = json!({ "paused": self.proposal(call) });
		}
		v
	}

	/// What a held call would do, for the person to agree to; `None` when the catalog, pulled anew,
	/// no longer holds it.
	pub(crate) fn proposal(&self, c: &Call) -> Option<Value> {
		let doc = self.catalog.document();
		let (path, method, op) = doc.operations().find(|(_, _, op)| op.operation_id.as_deref() == Some(c.operation.as_str()))?;
		Some(json!({
			"operation": c.operation,
			"method": method.to_uppercase(),
			"path": path,
			"summary": op.summary,
			"hints": hints(method, op),
			"with": { "path": c.path, "query": c.query, "body": c.body },
		}))
	}

	/// The operations that are their own tools (`x-tool`) and that `may` opens, as an agent is given them.
	pub fn own(&self, may: impl Fn(Option<&str>) -> bool) -> Vec<Own> {
		let doc = self.catalog.document();
		let components = serde_json::to_value(&doc.components).expect("components serialize")["schemas"].take();
		doc.operations()
			.filter(|(_, _, op)| op.extensions.get("x-tool") == Some(&Value::Bool(true)))
			.filter(|(_, _, op)| may(op.extensions.get("x-permission").and_then(Value::as_str)))
			.map(|(_, method, op)| {
				let id = op.operation_id.clone().expect("every operation has an id");
				let raw = serde_json::to_value(op).expect("an operation serializes");
				let mut properties = Map::new();
				let mut required = Vec::new();
				let mut path = Vec::new();
				for p in raw["parameters"].as_array().into_iter().flatten() {
					let name = p["name"].as_str().expect("a parameter has a name").to_owned();
					if p["in"] == "path" {
						path.push(name.clone());
					}
					if p["required"] == true {
						required.push(Value::String(name.clone()));
					}
					let mut schema = inline(&p["schema"], &components, &mut Vec::new());
					if let Some(d) = p["description"].as_str() {
						schema["description"] = Value::String(d.to_owned());
					}
					properties.insert(name, schema);
				}
				let body = raw["requestBody"]["content"]["application/json"]["schema"].clone();
				if !body.is_null() {
					properties.insert("body".into(), inline(&body, &components, &mut Vec::new()));
					required.push(Value::String("body".into()));
				}
				Own {
					name: tool_name(&id),
					title: title(&id),
					description: [op.summary.as_deref(), op.description.as_deref()].into_iter().flatten().collect::<Vec<_>>().join("\n\n"),
					input: serde_json::json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false }),
					hints: hints(method, op),
					operation: id,
					path,
				}
			})
			.collect()
	}

	/// Every tool `may`'s caller is given: `search`, a tool per [`Class`], each operation that is its
	/// own; with `page`, the in-page assistant's `open` and `run` too.
	pub fn definitions(&self, may: impl Fn(Option<&str>) -> bool + Copy, page: bool, approval: Approval) -> Vec<Def> {
		let held = held(approval);
		let schema = |s: ev_lib::api::schemars::Schema| serde_json::to_value(s).expect("a schema serializes");
		let mut defs = vec![Def {
			name: "search".into(),
			title: "Find an operation".into(),
			description: "Finds the Service-Arb API's operations matching what you need: their ids, parameters, body schemas, the tool that runs each (`tool`: read, write, spend, delete or send), whether running it twice is as once (`idempotent`) and what it may buy (`spends`). An empty query lists every operation you may call.".into(),
			input: schema(ev_lib::api::schemars::schema_for!(Search)),
			annotations: Annotations::READ,
			held: false,
		}];
		let call = schema(ev_lib::api::schemars::generate::SchemaSettings::draft07().into_generator().into_root_schema_for::<Call>());
		defs.extend(Class::VARIANTS.iter().map(|&class| Def {
			name: <&str>::from(class).into(),
			title: class.title().into(),
			description: format!(
				"Runs one operation of the Service-Arb API that {}, by its id from `search` (whose `tool` names this one), its path parameters, query and JSON body as `search` describes them, as the person asking; answers its status and body. {}",
				class.what(),
				class.held(approval)
			),
			input: call.clone(),
			annotations: class.annotations(matches!(class, Class::Read)),
			held: class.held_by(approval),
		}));
		if page {
			let views = serde_json::to_value(&*self.catalog.views()).expect("a table serializes");
			let listed: Vec<String> = views["views"]
				.as_object()
				.expect("a table holds its views")
				.iter()
				.filter(|(_, v)| may(v["needs"].as_str()))
				.map(|(name, v)| {
					let keys = |part: &str| {
						v[part]["properties"]
							.as_object()
							.expect("a view's params and query are objects")
							.keys()
							.cloned()
							.collect::<Vec<_>>()
					};
					let text = |field: &str| v[field].as_str().expect("a view has its path and description").to_owned();
					format!("- {name} ({}): {}; params {:?}, query {:?}", text("path"), text("description"), keys("params"), keys("query"))
				})
				.collect();
			defs.push(Def {
				name: "open".into(),
				title: "Offer a view".into(),
				description: format!("Offers a view as a link, by its name and params. The views:\n{}", listed.join("\n")),
				input: schema(ev_lib::api::schemars::schema_for!(Open)),
				annotations: Annotations::READ,
				held: false,
			});
			defs.push(Def {
				name: "run".into(),
				title: "Offer a key binding".into(),
				description: "Offers a binding of the page's keymap, by its id, as a button: the <page> block lists those bound now.".into(),
				input: schema(ev_lib::api::schemars::schema_for!(Run)),
				annotations: Annotations::READ,
				held: false,
			});
		}
		defs.push(Def {
			name: "execute".into(),
			title: "Run code over the operations".into(),
			description: format!(
				"Runs Starlark (Python's syntax, a smaller language) over the panel's operations as the person asking, apart from the panel: for work that takes several calls, or that would hand you more than you need. \
`call(operation, path = {{...}}, query = {{...}}, body = ...)` runs one by its id, as `search` names it, and returns `{{\"status\": ..., \"body\": ...}}`, whatever the status: check it. The panel's own refusal (no such operation, past {} calls, not agreed to) is status 403, its body `{{\"code\": \"refused\", \"error\": ...}}`. \
There is no `while`, `try`, `import` or `load`: loop with `for` over a `range`, and decide on values; `json.encode` and `json.decode` are there. \
Each run is a cell of one session, kept between runs: a later cell reads what earlier ones that ran to their end bound at their top level, so fetch once and keep it. Those values are frozen: to change one, bind the name again. A cell that fails hands on nothing. \
What it `print`s comes back, {} KiB a cell at most; why it failed comes back too. \
A cell is answered after {} s at most: one still running is told by its number, and `poll` follows it; it is stopped after {} s, its session with it, and so is one past {} MiB. \
{held} When the person agrees, the call goes on in the code; when they decline, it returns the refusal.",
				sa_sandbox::CALLS,
				sa_sandbox::OUTPUT >> 10,
				sa_sandbox::WAIT.as_secs(),
				sa_sandbox::LIMIT.as_secs(),
				sa_sandbox::HEAP >> 20
			),
			input: schema(ev_lib::api::schemars::schema_for!(Execute)),
			annotations: Annotations {
				read_only: false,
				destructive: true,
				idempotent: false,
				open_world: true,
			},
			held: false,
		});
		defs.push(Def {
			name: "poll".into(),
			title: "Follow running code".into(),
			description: format!(
				"Follows a cell `execute` answered while it still ran: what it printed since you were last told, once it says more, ends, or waits for the person on a call, or after {} s.",
				sa_sandbox::WAIT.as_secs()
			),
			input: schema(ev_lib::api::schemars::schema_for!(PollCell)),
			annotations: Annotations::READ,
			held: false,
		});
		defs.extend(self.own(may).into_iter().map(|t| Def {
			name: t.name,
			title: t.title,
			description: t.description,
			input: t.input,
			annotations: t.hints.tool.annotations(t.hints.idempotent),
			held: t.hints.tool.held_by(approval),
		}));
		defs
	}

	/// The href `open` offers: a view of the table `may`'s caller may open, its params of its own.
	pub fn open(&self, open: &Open, may: impl Fn(Option<&str>) -> bool) -> Result<String, String> {
		let views = self.catalog.views();
		let entry = serde_json::to_value(&*views).expect("a table serializes")["views"][&open.view].take();
		if entry.is_null() {
			return Err(format!("no view {:?}: open names one of the views listed", open.view));
		}
		if !may(entry["needs"].as_str()) {
			return Err(format!("{} is not the person's to open", open.view));
		}
		let at = ev_lib::views::At {
			view: open.view.clone(),
			params: open.params.clone(),
		};
		views.href(&at, &Map::new()).map_err(|e| e.to_string())
	}
}

/// A tool as every transport gives it.
pub struct Def {
	pub name: String,
	/// What a person reads it as.
	pub title: String,
	pub description: String,
	/// A JSON Schema with nothing to resolve.
	pub input: Value,
	pub annotations: Annotations,
	/// The level it was listed for holds it: it runs once the person agreed.
	pub held: bool,
}

/// What a tool does to the world, as MCP's annotations say it.
#[derive(Clone, Copy, Debug)]
pub struct Annotations {
	pub read_only: bool,
	/// It may change or remove what is there, or do what is not taken back.
	pub destructive: bool,
	pub idempotent: bool,
	/// It reaches past the person's records: a vendor bought from, someone sent to.
	pub open_world: bool,
}
impl Annotations {
	const READ: Self = Self {
		read_only: true,
		destructive: false,
		idempotent: true,
		open_world: false,
	};
}

/// Offers a view as a link: one of the views' table, its params by name.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Open {
	/// A view's name.
	pub view: String,
	/// Its params and query keys, by name.
	pub params: Map<String, Value>,
	pub label: String,
}

/// Starlark over the catalog's operations, run apart, as the caller.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Execute {
	/// The code, `call` in scope: `gmbs = call("list_gmbs")` then `if gmbs["status"] != 200: fail(gmbs["body"])`.
	/// What it `print`s is what comes back.
	pub code: String,
}

/// Follows a cell of the session's.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PollCell {
	/// Its number, as `execute` answered it.
	pub cell: usize,
}

/// Offers a binding of the page's keymap as a button.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Run {
	/// A binding's id, as the page names it.
	pub binding: String,
	pub label: String,
}

/// An operation that is its own tool.
pub struct Own {
	pub name: String,
	pub title: String,
	pub description: String,
	/// Its parameters by name, and its JSON body as `body`: a JSON Schema with nothing to resolve.
	pub input: Value,
	pub hints: Hints,
	operation: String,
	/// Which of the input's names are the path's.
	path: Vec<String>,
}
impl Own {
	/// The call its input stands for: the path's parameters, the query's, and the body.
	pub fn call(&self, mut input: Map<String, Value>) -> Call {
		let body = input.remove("body");
		let (path, query) = input.into_iter().partition(|(k, _)| self.path.contains(k));
		Call {
			operation: self.operation.clone(),
			path: Some(path),
			query: Some(query),
			body,
		}
	}
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Search {
	/// What the operation should do, in words: "move a GBP to verified". Empty lists every
	/// operation by id and summary.
	pub query: String,
}

/// An operation, as an agent needs it to call it.
#[derive(Serialize)]
pub struct Found {
	pub id: String,
	pub method: String,
	pub path: String,
	pub summary: Option<String>,
	pub description: Option<String>,
	#[serde(flatten)]
	pub hints: Hints,
	pub parameters: Value,
	pub body: Option<Value>,
}

/// What an operation does to the world, from its method and what its author said of it.
#[derive(Clone, Debug, Serialize)]
pub struct Hints {
	/// The tool that runs it.
	pub tool: Class,
	pub idempotent: bool,
	/// The priced items it may buy: a Places request, a cloud phone's minutes.
	pub spends: Vec<Item>,
}

/// What an operation does, as the one tool that runs it: none runs another's, so a tool's
/// annotations hold for every call of it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, strum::EnumString, strum::IntoStaticStr, strum::VariantArray)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum Class {
	/// Reads, and buys nothing.
	Read,
	/// Changes the person's records, and neither deletes, sends nor buys.
	Write,
	/// Buys with the person's money.
	Spend,
	/// Removes something.
	Delete,
	/// Sends something to someone outside (`x-outward`): not taken back.
	Send,
}
impl Class {
	fn of(method: &str, op: &Operation, spends: bool) -> Self {
		match () {
			() if op.extensions.get("x-outward") == Some(&Value::Bool(true)) => Self::Send,
			() if method == "delete" => Self::Delete,
			() if spends => Self::Spend,
			() if method == "get" => Self::Read,
			() => Self::Write,
		}
	}

	/// Whether `approval` waits for the person before one of these runs.
	pub fn held_by(self, approval: Approval) -> bool {
		match self {
			Self::Read | Self::Write => false,
			Self::Spend => approval < Approval::Spend,
			Self::Delete | Self::Send => approval < Approval::Act,
		}
	}

	fn title(self) -> &'static str {
		match self {
			Self::Read => "Read",
			Self::Write => "Change a record",
			Self::Spend => "Buy",
			Self::Delete => "Delete",
			Self::Send => "Send outside",
		}
	}

	fn what(self) -> &'static str {
		match self {
			Self::Read => "only reads, and buys nothing",
			Self::Write => "changes the person's records, and neither deletes, sends nor buys",
			Self::Spend =>
				"buys something, paid in dollars from the person's credits and what they allocated to Service-Arb (Google Places requests, a model's answer, a browser's or a phone's minutes, a study's searches)",
			Self::Delete => "removes something",
			Self::Send => "sends something to someone outside the panel (mail to Google's support, a message to a chat or a webhook), which is not taken back",
		}
	}

	fn held(self, approval: Approval) -> &'static str {
		match (self, self.held_by(approval)) {
			(Self::Read | Self::Write, _) => "",
			(_, true) => "It is not run on its own: it is proposed, and runs once the person agreed to it.",
			(Self::Spend, false) => "It runs on its own: the person lets you spend without asking.",
			(_, false) => "It runs on its own: the person lets you act without asking.",
		}
	}

	fn annotations(self, idempotent: bool) -> Annotations {
		Annotations {
			read_only: self == Self::Read,
			destructive: self != Self::Read,
			idempotent,
			open_world: matches!(self, Self::Spend | Self::Send),
		}
	}
}

/// How [`Tools::call`] goes through the gate.
pub enum Via {
	/// An agent's, which its relay held as the level holds it, and who started it.
	Agent(Start),
	/// Its bearer's own, which the gate holds, run once it comes with the id it was held under and its person ran it.
	Gate(Option<Uuid>),
}

/// An agent's call through the app, and who started it: the gate's to read, never a request's own.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Agent(pub(crate) Start);

/// A bearer's write whose operation a level may hold: its body read whole and hashed (as canonical JSON, its keys sorted)
/// for [`hold`] to bind a held call to, and the id [`hold`] holds it under answered in [`CONFIRMATION`].
pub(crate) async fn bind(State(catalog): State<Catalog>, req: Request<Body>, next: Next) -> Response {
	let path = req.extensions().get::<OriginalUri>().expect("axum's Router sets it on every request").0.path();
	if !req.headers().contains_key(header::AUTHORIZATION) || held_as(&catalog, req.method(), path, Approval::Ask).is_none() {
		return next.run(req).await;
	}
	let (mut parts, body) = req.into_parts();
	let bytes = match to_bytes(body, HELD_BODY).await {
		Ok(b) => b,
		Err(e) => return Refusal::new(Code::TooLarge, format!("a call a level may hold sends at most {HELD_BODY} bytes: {e}")).into_response(),
	};
	let canonical = match serde_json::from_slice::<Value>(&bytes) {
		Ok(mut v) => {
			v.sort_all_objects();
			v.to_string()
		}
		Err(_) => String::from_utf8_lossy(&bytes).into_owned(), // no JSON: bound as sent
	};
	parts.extensions.insert(Bound(Arc::from(canonical)));
	let minted = Minted::default();
	parts.extensions.insert(minted.clone());
	let mut res = next.run(Request::from_parts(parts, Body::from(bytes))).await;
	if let Some(id) = minted.0.get() {
		res.headers_mut()
			.insert(CONFIRMATION, HeaderValue::from_str(&id.to_string()).expect("a UUID is a header's value"));
	}
	res
}

/// A body [`bind`] read, as a held call is bound to it.
#[derive(Clone)]
struct Bound(Arc<str>);

/// Where [`hold`] leaves the id it held a call under, for [`bind`] to answer.
#[derive(Clone, Default)]
struct Minted(Arc<OnceLock<Uuid>>);

/// What the operation `method path` does, when `approval` holds it. A service's operation the catalog does not hold yet is a
/// read as a GET (a service buys only on a write), else held.
fn held_as(catalog: &Catalog, method: &Method, path: &str, approval: Approval) -> Option<String> {
	match catalog.operation(method, path, |template, op| {
		let class: Class = op.extensions["x-class"]
			.as_str()
			.and_then(|c| c.parse().ok())
			.expect("x-class set on every operation as a Class when pulled");
		let id = op.operation_id.as_deref().expect("every operation has an id");
		let summary = op.summary.as_deref().map_or_else(String::new, |s| format!(": {s}"));
		class.held_by(approval).then(|| format!("{method} {template} ({id}{summary}) {}", class.what()))
	}) {
		Some(what) => what,
		None if matches!(*method, Method::GET | Method::HEAD) => None,
		None => Some(format!("{method} {path} is no operation the catalog holds, so what it does is not known")),
	}
}

/// A bearer's own request (an agent's relayed call was held by its relay), held as its level holds its operation's
/// class at `uri` (docs/ARCHITECTURE.md, Held calls): its person is told what it would do, to run or refuse it, and it is
/// refused with the id it is held under. The same request sent again by the same bearer with that id in
/// [`CONFIRMATION`] runs once its person ran it, once, as theirs.
pub(crate) async fn hold(panel: &Panel, catalog: &Catalog, parts: &request::Parts, uri: &Uri, caller: &mut crate::signin::Caller) -> Result<(), Refusal<Code>> {
	let Some(granted) = caller.granted else { return Ok(()) };
	if granted.approval == Approval::Act || parts.extensions.get::<Agent>().is_some() {
		return Ok(());
	}
	let Some(what) = held_as(catalog, &parts.method, uri.path(), granted.approval) else {
		return Ok(());
	};
	let Bound(body) = parts.extensions.get::<Bound>().expect("bind reads the body of what any level may hold");
	let target = uri.path_and_query().map_or(uri.path(), PathAndQuery::as_str);
	let binding = Sha256::new()
		.chain_update(parts.method.as_str())
		.chain_update([0])
		.chain_update(target)
		.chain_update([0])
		.chain_update(body.as_bytes())
		.finalize()
		.into();
	let what = match body.is_empty() {
		true => format!("{what}\n{} {target}", parts.method),
		false => format!("{}\n{} {target}\n{}", what, parts.method, one_line(body, BODY_SHOWN)),
	};
	let quote = catalog
		.quote(&parts.method, uri.path())
		.map_err(|why| Refusal::new(Code::BadRequest, why))?
		.map(|(units, _)| units);
	let h = Hold {
		user: caller.user_id,
		bearer: granted.grant,
		binding,
		what: &what,
		quote: quote.as_ref(),
	};
	let minted = parts.extensions.get::<Minted>().expect("bind leaves where the id goes");
	let level = <&str>::from(granted.approval);
	let now = Timestamp::now();
	let taken = match parts.headers.get(CONFIRMATION) {
		None => String::new(),
		Some(v) => {
			let id: Uuid = v
				.to_str()
				.ok()
				.and_then(|v| v.parse().ok())
				.ok_or_else(|| Refusal::new(Code::BadRequest, format!("{CONFIRMATION} is the id a call was held under")))?;
			match panel.confirm_call(id, &h, now).await? {
				Confirmed::Runs => {
					caller.start = Start::Person; // its person ran it
					return Ok(());
				}
				Confirmed::Waiting(until) => {
					minted.0.set(id).expect("one hold a request");
					return Err(Refusal::new(
						Code::Held,
						format!("not run yet: its person has not run it from their alerts. Send it again with `{CONFIRMATION}: {id}` once they have, before {until}."),
					));
				}
				Confirmed::Refused => return Err(Refusal::new(Code::Forbidden, "not run: its person refused it")),
				Confirmed::Unusable(why) => format!(" ({CONFIRMATION} {id} was not taken: {why})"),
			}
		}
	};
	let (id, until) = panel.hold_call(&h, now).await?;
	minted.0.set(id).expect("one hold a request");
	Err(Refusal::new(
		Code::Held,
		format!(
			"not run: {what}\nThis caller's level ({level}) holds it for its person{taken}, who is asked to run or refuse it in the panel's alerts and on Telegram. Once they ran it, send this same request again with `{CONFIRMATION}: {id}`, before {until}; it runs once. Or raise the level on the account page."
		),
	))
}

/// How the approval level takes a call.
pub(crate) enum Gate {
	Runs,
	/// It destroys or spends, and runs on its own: an action already done.
	OnItsOwn,
	/// The person agrees first.
	Held,
}

/// What `approval` holds for the person, as a tool's description says it.
pub(crate) fn held(approval: Approval) -> &'static str {
	match approval {
		Approval::Ask => "A call of an operation whose tool is spend, delete or send is not run on its own: it is proposed, for the person to agree to.",
		Approval::Spend => "A call of an operation whose tool is spend runs; one whose tool is delete or send is proposed, for the person to agree to.",
		Approval::Act => "Every operation runs, what spends, deletes or sends included: the person lets you act on your own.",
	}
}

/// What a person reads an operation's own tool as: `playbook.search` is "Playbook search".
fn title(operation: &str) -> String {
	let words = operation.replacen('.', " ", 1).replace('_', " ");
	let mut chars = words.chars();
	chars.next().map(|c| c.to_uppercase().chain(chars).collect()).expect("an operation id is not empty")
}

/// What an agent is named an operation by when it is its own tool: `playbook.search` is `playbook_search`.
pub(crate) fn tool_name(operation: &str) -> String {
	operation.replacen('.', "_", 1)
}

/// What of a request says who the caller is.
fn credentials_of(headers: &HeaderMap) -> HeaderMap {
	[header::COOKIE.as_str(), header::AUTHORIZATION.as_str(), crate::cookies::CSRF_HEADER]
		.into_iter()
		.filter_map(|name| headers.get(name).map(|v| (header::HeaderName::from_static(name), v.clone())))
		.collect()
}

/// `schema` with every `$ref` to `components` put in place.
fn inline(schema: &Value, components: &Value, within: &mut Vec<String>) -> Value {
	match schema {
		Value::Object(o) => {
			if let Some(name) = o.get("$ref").and_then(Value::as_str).and_then(|r| r.strip_prefix("#/components/schemas/")) {
				assert!(!within.iter().any(|n| n == name), "{name} holds itself: a tool's input is no recursive schema");
				within.push(name.to_owned());
				let inlined = inline(&components[name], components, within);
				within.pop();
				return inlined;
			}
			Value::Object(o.iter().map(|(k, v)| (k.clone(), inline(v, components, within))).collect())
		}
		Value::Array(a) => Value::Array(a.iter().map(|v| inline(v, components, within)).collect()),
		v => v.clone(),
	}
}

pub(crate) fn hints(method: &str, op: &Operation) -> Hints {
	let spends: Vec<Item> = op
		.extensions
		.get("x-spends")
		.map_or_else(Vec::new, |v| serde_json::from_value(v.clone()).expect("x-spends names priced items"));
	Hints {
		tool: Class::of(method, op, !spends.is_empty()),
		idempotent: matches!(method, "get" | "put" | "delete"),
		spends,
	}
}

fn refs(v: &Value, out: &mut Vec<String>) {
	match v {
		Value::Object(o) => {
			if let Some(name) = o.get("$ref").and_then(Value::as_str).and_then(|r| r.strip_prefix("#/components/schemas/")) {
				out.push(name.to_owned());
			}
			o.values().for_each(|v| refs(v, out));
		}
		Value::Array(a) => a.iter().for_each(|v| refs(v, out)),
		_ => {}
	}
}
