//! A person's arrangement of a page's dock is theirs alone, per band, until they reset it.

use axum::{
	Router,
	http::{Method, StatusCode},
};
use sa_panel::testing::{TestDb, admin, panel};
use sa_server::testing::{self, Browser};
use serde_json::{Value, json};

#[tokio::test]
async fn a_layout_is_kept_per_person_and_band_until_reset() {
	let db = TestDb::create().await;
	let panel = panel(&db).await;
	let (base, _) = testing::upstream(Router::new()).await;
	let app = testing::app(panel, admin(), &base);
	let mut me = Browser::default();
	me.sign_in(&app).await;
	let mut other = Browser::default();
	other.sign_in_as(&app, "other@x.com").await;
	let none = json!({ "sm": null, "md": null, "xl": null });

	let (status, read) = me.call(&app, Method::GET, "/api/v1/me/layouts/admin_tokens", None).await;
	assert_eq!((status, read), (StatusCode::OK, none.clone()));

	let layout = r#"{"v":1,"cells":[]}"#;
	let (status, body) = me.call(&app, Method::PUT, "/api/v1/me/layouts/admin_tokens/md", Some(json!({ "layout": layout }))).await;
	assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
	let (_, read) = me.call(&app, Method::GET, "/api/v1/me/layouts/admin_tokens", None).await;
	assert_eq!(read, json!({ "sm": null, "md": layout, "xl": null }));
	let (_, theirs) = other.call(&app, Method::GET, "/api/v1/me/layouts/admin_tokens", None).await;
	assert_eq!(theirs, none);

	let (status, _) = me.call(&app, Method::PUT, "/api/v1/me/layouts/admin_tokens/md", Some(json!({ "layout": "not json" }))).await;
	assert_eq!(status, StatusCode::BAD_REQUEST);
	let (status, _) = me.call(&app, Method::PUT, "/api/v1/me/layouts/admin_tokens/lg", Some(json!({ "layout": layout }))).await;
	assert_eq!(status, StatusCode::NOT_FOUND);
	let (status, _) = me.call(&app, Method::GET, "/api/v1/me/layouts/nowhere", None).await;
	assert_eq!(status, StatusCode::NOT_FOUND);

	let (status, _) = me.call(&app, Method::DELETE, "/api/v1/me/layouts/admin_tokens", None).await;
	assert_eq!(status, StatusCode::NO_CONTENT);
	let (_, read): (_, Value) = me.call(&app, Method::GET, "/api/v1/me/layouts/admin_tokens", None).await;
	assert_eq!(read, none);
}
