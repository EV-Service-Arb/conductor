//! `custody`: Cloud Run's service (`CUSTODY_KMS_KEY`, answering `CUSTODY_CALLER` alone), or a local one for
//! development (`CUSTODY_LOCAL_KEY`, loopback only, never in production).

use std::net::SocketAddr;

use eyre::WrapErr;
use sa_custody::{Custody, Kek, Kms};
use zeroize::Zeroizing;

#[tokio::main]
async fn main() -> eyre::Result<()> {
	rustls::crypto::ring::default_provider().install_default().expect("the first thing main does");
	tracing_subscriber::fmt()
		.with_writer(std::io::stderr)
		.with_env_filter(tracing_subscriber::EnvFilter::new("info"))
		.init();
	let var = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
	let bind: SocketAddr = match (var("CUSTODY_BIND"), var("PORT")) {
		(Some(bind), _) => bind.parse().wrap_err("CUSTODY_BIND")?,
		(None, Some(port)) => SocketAddr::from(([0, 0, 0, 0], port.parse().wrap_err("PORT")?)),
		(None, None) => eyre::bail!("CUSTODY_BIND, or Cloud Run's PORT"),
	};
	let (kek, caller) = match (var("CUSTODY_KMS_KEY"), var("CUSTODY_LOCAL_KEY")) {
		(Some(key), None) => (
			Kek::Kms(Kms::new(key)),
			Some(var("CUSTODY_CALLER").ok_or_else(|| eyre::eyre!("CUSTODY_KMS_KEY answers CUSTODY_CALLER alone"))?),
		),
		(None, Some(hex)) => {
			eyre::ensure!(var("APP_ENV").as_deref() != Some("production"), "CUSTODY_LOCAL_KEY in production");
			eyre::ensure!(bind.ip().is_loopback(), "CUSTODY_LOCAL_KEY off loopback: nothing checks who calls");
			let raw = Zeroizing::new(hex::decode(hex.trim()).wrap_err("CUSTODY_LOCAL_KEY is not hex")?);
			(Kek::Local(Zeroizing::new(raw.as_slice().try_into().wrap_err("CUSTODY_LOCAL_KEY is 32 bytes")?)), None)
		}
		_ => eyre::bail!("one of CUSTODY_KMS_KEY and CUSTODY_LOCAL_KEY"),
	};
	let listener = tokio::net::TcpListener::bind(bind).await.wrap_err_with(|| format!("binding {bind}"))?;
	tracing::info!(%bind, "custody serving");
	axum::serve(listener, sa_custody::router(Custody::new(kek, caller))).await.wrap_err("custody's server")
}
