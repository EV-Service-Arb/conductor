//! A gmail's businesses as Business Profile lists them (`/locations`), read in a running browser's
//! own devtools: a tab of its own, closed after; the list read by a script in an isolated world, so
//! no page script sees it, and `Runtime` never enabled. "Next" is pressed with trusted mouse events
//! until every page is read; the list's own count is what "every" is checked against.

use std::time::Duration;

use futures::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::{Instant, sleep, timeout};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, tungstenite::Message};

use crate::{Business, BusinessState};

/// The list in English, whatever the account's language: its statuses are read by their words.
const LIST: &str = "https://business.google.com/locations?hl=en";
/// One page of the list, from its open or its "Next".
const PAGE_WITHIN: Duration = Duration::from_secs(45);
const CALL_WITHIN: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(500);

/// Why the list was not read.
#[derive(Debug)]
pub enum Unread {
	/// Google asks to sign in: the gmail is not signed in in this browser.
	SignedOut,
	/// The browser, or the page, was not as expected: what was seen.
	Failed(String),
}

impl std::fmt::Display for Unread {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match self {
			Self::SignedOut => f.write_str("Google asks to sign in: the gmail is not signed in in its browser"),
			Self::Failed(why) => f.write_str(why),
		}
	}
}

/// Every business the list shows, from the browser whose devtools are `devtools` (its
/// browser-wide socket). `authuser`: which of several signed-in accounts; `None`, the first.
pub async fn read(devtools: &str, authuser: Option<&str>) -> Result<Vec<Business>, Unread> {
	let (ws, _) = tokio_tungstenite::connect_async(devtools).await.map_err(|e| Unread::Failed(format!("its devtools: {e}")))?;
	let mut cdp = Cdp { ws, next: 0 };
	let url = match authuser {
		Some(a) => format!("{LIST}&authuser={}", url::form_urlencoded::byte_serialize(a.as_bytes()).collect::<String>()),
		None => LIST.to_owned(),
	};
	let target = cdp.call(None, "Target.createTarget", json!({ "url": url })).await?["targetId"]
		.as_str()
		.ok_or_else(|| Unread::Failed("createTarget without a targetId".to_owned()))?
		.to_owned();
	let read = pages(&mut cdp, &target, authuser).await;
	let closed = cdp.call(None, "Target.closeTarget", json!({ "targetId": target })).await;
	let read = read?;
	closed?;
	Ok(read)
}

async fn pages(cdp: &mut Cdp, target: &str, authuser: Option<&str>) -> Result<Vec<Business>, Unread> {
	let mut all: Vec<Business> = Vec::new();
	let mut after = None;
	//LOOP: one page of the list per turn, until "Next" is disabled
	loop {
		let (seen, total) = page(cdp, target, after.as_deref()).await?;
		if let Some(a) = authuser
			&& !seen.account.as_deref().is_some_and(|l| l.contains(&format!("({a})")))
		{
			return Err(Unread::Failed(format!("the list is {:?}'s, not {a}'s", seen.account)));
		}
		for r in &seen.rows {
			let b = business(r)?;
			if !all.iter().any(|x| x.location == b.location) {
				all.push(b);
			}
		}
		if seen.next != Some(true) {
			if all.len() != total {
				return Err(Unread::Failed(format!("the list counts {total} businesses, and {} were read off its pages", all.len())));
			}
			return Ok(all);
		}
		press_next(cdp, target).await?;
		after = seen.range;
	}
}

/// What `businesses.js` sees.
#[derive(Debug, Deserialize)]
struct Seen {
	/// "1-10 of 23".
	range: Option<String>,
	next: Option<bool>,
	/// "Google Account: <name> (<email>)".
	account: Option<String>,
	rows: Vec<Row>,
	text: String,
}

#[derive(Debug, Deserialize)]
struct Row {
	link: Option<String>,
	name: Option<String>,
	address: Option<String>,
	store_code: Option<String>,
	status: Option<String>,
	verify: bool,
}

/// The page once its rows are all there (and its range is past `after`, the one before "Next"),
/// with the list's count.
async fn page(cdp: &mut Cdp, target: &str, after: Option<&str>) -> Result<(Seen, usize), Unread> {
	let deadline = Instant::now() + PAGE_WITHIN;
	//LOOP: polled until the page shows its rows; PAGE_WITHIN bounds it
	loop {
		let info = cdp.call(None, "Target.getTargetInfo", json!({ "targetId": target })).await?;
		let at = info["targetInfo"]["url"]
			.as_str()
			.ok_or_else(|| Unread::Failed(format!("getTargetInfo without a url: {info}")))?
			.to_owned();
		let host = url::Url::parse(&at).ok().and_then(|u| u.host_str().map(str::to_owned));
		if host.as_deref() == Some("accounts.google.com") {
			return Err(Unread::SignedOut);
		}
		let last = match look(cdp, target).await {
			Ok(seen) => {
				let ready = seen.range.as_deref().filter(|r| Some(*r) != after).and_then(range);
				if let Some((shown, total)) = ready
					&& seen.rows.len() == shown
				{
					return Ok((seen, total));
				}
				format!("{at}: {} rows, range {:?}, next {:?}; {:?}", seen.rows.len(), seen.range, seen.next, seen.text)
			}
			// mid-navigation: the target's session or its frame is gone, the next turn has the new one
			Err(why) => format!("{at}: {why}"),
		};
		if Instant::now() >= deadline {
			return Err(Unread::Failed(format!("no list of businesses within {}s; last seen {last}", PAGE_WITHIN.as_secs())));
		}
		sleep(POLL).await;
	}
}

/// Rows shown and the list's count, of "1-10 of 23" (an empty list: "0 of 0").
fn range(r: &str) -> Option<(usize, usize)> {
	let (span, total) = r.trim().split_once(" of ")?;
	let total = total.trim().parse().ok()?;
	let shown = match span.split_once(['-', '–']) {
		Some((from, to)) => to.trim().parse::<usize>().ok()?.checked_sub(from.trim().parse().ok()?)? + 1,
		None => span.trim().parse().ok()?,
	};
	Some((shown, total))
}

fn business(r: &Row) -> Result<Business, Unread> {
	let failed = |what: &str| Unread::Failed(format!("a row of the list {what}: {r:?}"));
	let location = r
		.link
		.as_deref()
		.and_then(|l| l.split("/n/").nth(1)?.split('/').next())
		.filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
		.ok_or_else(|| failed("has no /n/<id>/ link"))?
		.to_owned();
	let some = |s: &Option<String>| s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
	let name = some(&r.name).ok_or_else(|| failed("has no name"))?;
	let status = some(&r.status).ok_or_else(|| failed("has no status"))?;
	let state = match status.as_str() {
		"Verified" => BusinessState::Verified,
		"Suspended" => BusinessState::Suspended,
		"Verification required" | "Processing" | "Pending verification" | "Pending" | "Unverified" | "Not verified" => BusinessState::Verifying,
		_ if r.verify => BusinessState::Verifying,
		other => return Err(failed(&format!("has the status {other:?}, which is none of Verified, Suspended, or a verification's"))),
	};
	Ok(Business {
		location,
		name,
		address: some(&r.address),
		store_code: some(&r.store_code),
		state,
		maps: None,
	})
}

/// `businesses.js`'s answer, in a world of its own on the target's main frame.
async fn look(cdp: &mut Cdp, target: &str) -> Result<Seen, Unread> {
	let session = attach(cdp, target).await?;
	let seen = async {
		let frame = cdp.call(Some(&session), "Page.getFrameTree", json!({})).await?["frameTree"]["frame"]["id"].clone();
		let world = cdp
			.call(Some(&session), "Page.createIsolatedWorld", json!({ "frameId": frame, "worldName": "sa_browsers" }))
			.await?["executionContextId"]
			.clone();
		let v = cdp
			.call(
				Some(&session),
				"Runtime.evaluate",
				json!({ "expression": include_str!("businesses.js"), "contextId": world, "returnByValue": true }),
			)
			.await?;
		if let Some(e) = v.get("exceptionDetails") {
			return Err(Unread::Failed(format!("businesses.js threw: {e}")));
		}
		serde_json::from_value::<Seen>(v["result"]["value"].clone()).map_err(|e| Unread::Failed(format!("businesses.js answered {}: {e}", v["result"])))
	}
	.await;
	// the session dies with a navigation by itself: nothing left to detach
	let _detached = cdp.call(None, "Target.detachFromTarget", json!({ "sessionId": session })).await;
	seen
}

async fn attach(cdp: &mut Cdp, target: &str) -> Result<String, Unread> {
	cdp.call(None, "Target.attachToTarget", json!({ "targetId": target, "flatten": true })).await?["sessionId"]
		.as_str()
		.map(str::to_owned)
		.ok_or_else(|| Unread::Failed("attachToTarget without a sessionId".to_owned()))
}

/// At the centre of "Next", scrolled into view, as a mouse would.
async fn press_next(cdp: &mut Cdp, target: &str) -> Result<(), Unread> {
	let session = attach(cdp, target).await?;
	let pressed = async {
		let node = cdp.call(Some(&session), "DOM.getDocument", json!({ "depth": 0 })).await?["root"]["nodeId"].clone();
		let found = cdp
			.call(
				Some(&session),
				"DOM.querySelector",
				json!({ "nodeId": node, "selector": r#"[data-paginate="next"] [role="button"]"# }),
			)
			.await?["nodeId"]
			.clone();
		if found == 0 {
			return Err(Unread::Failed("\"Next\" is gone from the list".to_owned()));
		}
		cdp.call(Some(&session), "DOM.scrollIntoViewIfNeeded", json!({ "nodeId": found })).await?;
		let quad = cdp.call(Some(&session), "DOM.getBoxModel", json!({ "nodeId": found })).await?["model"]["border"].clone();
		let q: Vec<f64> = quad.as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
		let [x0, y0, x1, y1, x2, y2, x3, y3] = q[..] else {
			return Err(Unread::Failed(format!("\"Next\" has no box: {quad}")));
		};
		let (x, y) = ((x0 + x1 + x2 + x3) / 4.0, (y0 + y1 + y2 + y3) / 4.0);
		cdp.call(
			Some(&session),
			"Input.dispatchMouseEvent",
			json!({ "type": "mouseMoved", "x": x, "y": y, "button": "none", "buttons": 0 }),
		)
		.await?;
		for (kind, buttons) in [("mousePressed", 1), ("mouseReleased", 0)] {
			cdp.call(
				Some(&session),
				"Input.dispatchMouseEvent",
				json!({ "type": kind, "x": x, "y": y, "button": "left", "buttons": buttons, "clickCount": 1 }),
			)
			.await?;
		}
		Ok(())
	}
	.await;
	cdp.call(None, "Target.detachFromTarget", json!({ "sessionId": session })).await?;
	pressed
}

struct Cdp {
	ws: WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
	next: u64,
}

impl Cdp {
	/// Events in between are dropped: none is subscribed to.
	async fn call(&mut self, session: Option<&str>, method: &str, params: Value) -> Result<Value, Unread> {
		self.next += 1;
		let id = self.next;
		let mut m = json!({ "id": id, "method": method, "params": params });
		if let Some(s) = session {
			m["sessionId"] = s.into();
		}
		let gone = |e: String| Unread::Failed(format!("devtools, at {method}: {e}"));
		self.ws.send(Message::text(m.to_string())).await.map_err(|e| gone(e.to_string()))?;
		let answer = timeout(CALL_WITHIN, async {
			//LOOP: until the answer to `id`; pings are answered by tungstenite itself
			loop {
				let Some(m) = self.ws.next().await else { return Err(gone("closed".to_owned())) };
				let Message::Text(t) = m.map_err(|e| gone(e.to_string()))? else { continue };
				let v: Value = serde_json::from_str(&t).map_err(|e| gone(e.to_string()))?;
				if v["id"].as_u64() == Some(id) {
					return Ok(v);
				}
			}
		})
		.await
		.map_err(|_| gone(format!("no answer within {}s", CALL_WITHIN.as_secs())))??;
		match answer.get("error") {
			Some(e) => Err(gone(format!("refused: {e}"))),
			None => Ok(answer["result"].clone()),
		}
	}
}
