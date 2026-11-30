//! The businesses Business Profile lists, read by the runner's own reader from a browser already
//! running with devtools open (a desktop Chrome signed in to the gmail will do), printed as JSON:
//!
//! ```text
//! cargo r -p sa_browsers --example businesses -- http://localhost:49300 [<the gmail, when several are signed in>]
//! ```

use eyre::eyre;
use serde_json::Value;

#[tokio::main]
async fn main() -> eyre::Result<()> {
	color_eyre::install()?;
	let _ = rustls::crypto::ring::default_provider().install_default(); //IGNORED_ERROR: Err is "a provider is already installed", which is all reqwest needs
	let mut args = std::env::args().skip(1);
	let endpoint = args.next().ok_or_else(|| eyre!("<devtools http endpoint> [<gmail>]"))?;
	let authuser = args.next();
	let version: Value = reqwest::get(format!("{}/json/version", endpoint.trim_end_matches('/'))).await?.error_for_status()?.json().await?;
	let devtools = version["webSocketDebuggerUrl"].as_str().ok_or_else(|| eyre!("/json/version names no socket: {version}"))?;
	let listed = sa_browsers::businesses::read(devtools, authuser.as_deref()).await.map_err(|e| eyre!("{e}"))?;
	println!("{}", serde_json::to_string_pretty(&listed)?);
	Ok(())
}
