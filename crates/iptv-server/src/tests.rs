use crate::{api, config::{Account, Client, Config}, state::App};
use axum::{body::{Body, to_bytes}, http::{Request, StatusCode}, Router};
use iptv_core::portal_settings::PortalSettings;
use iptv_library::Item;
use serde_json::{json, Value};
use std::{fs, path::PathBuf, sync::atomic::{AtomicU64, Ordering}};
use tower::ServiceExt;

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

struct Fixture { dir: PathBuf }
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!("iptv-a2-{}-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();
        Self { dir }
    }
    fn account(&self, id: &str, mac: &str, url: &str) -> Account {
        use std::io::Write;
        let path = self.dir.join(format!("{id}.json"));
        let settings = PortalSettings {
            endpoint: url.into(), mac: mac.into(), profile: "Default".into(), ..Default::default()
        };
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(&path).unwrap().write_all(&serde_json::to_vec(&settings).unwrap()).unwrap();
        Account { id: id.into(), label: id.into(), settings: path }
    }
    fn config(&self, url: &str) -> Config {
        Config {
            listen: "127.0.0.1:0".parse().unwrap(), database: self.dir.join("library.sqlite"),
            accounts: vec![self.account("one", "02:00:00:00:00:01", url),
                self.account("two", "02:00:00:00:00:02", url)],
            clients: vec![client("a", A, "one", "Alice"), client("b", B, "one", "Bob"),
                client("c", C, "two", "Alice")],
        }
    }
}
impl Drop for Fixture { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.dir); } }
fn client(id: &str, token: &str, account: &str, profile: &str) -> Client {
    Client { id: id.into(), token: token.into(), account: account.into(), profile: profile.into(), profile_id: None }
}

async fn request(router: &Router, method: &str, path: &str, token: Option<&str>, payload: Option<Value>) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(path);
    if let Some(token) = token { req = req.header("authorization", format!("Bearer {token}")); }
    let body = if let Some(payload) = payload {
        req = req.header("content-type", "application/json");
        Body::from(payload.to_string())
    } else { Body::empty() };
    let response = router.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn authenticated_routes_isolate_accounts_profiles_and_redact_provider_data() {
    let fixture = Fixture::new();
    let app = App::new(fixture.config("http://127.0.0.1:9")).unwrap();
    let key = app.portals["one"].key.clone();
    app.store.run(move |db| {
        db.category(&key, "movie", "category", "Movies")?;
        db.merge_category(&key, "movie", "category", &[Item {
            id: "same-id".into(), kind: "movie".into(), parent: None, title: "One movie".into(),
            raw: r#"{"cmd":"https://private.invalid/secret"}"#.into(), added: None,
        }], true)
    }).await.unwrap();
    let other = app.portals["two"].key.clone();
    app.store.run(move |db| {
        db.category(&other, "movie", "category", "Movies")?;
        db.merge_category(&other, "movie", "category", &[Item {
            id: "same-id".into(), kind: "movie".into(), parent: None, title: "Two movie".into(),
            raw: "{}".into(), added: None,
        }], true)
    }).await.unwrap();
    let router = api::router(app.clone());
    assert_eq!(request(&router, "GET", "/api/v1/health", None, None).await.0, StatusCode::OK);
    assert_eq!(request(&router, "GET", "/api/v1/catalog?kind=movie", None, None).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(request(&router, "GET", "/api/v1/portals/two/connection", Some(A), None).await.0, StatusCode::FORBIDDEN);
    let path = "/api/v1/catalog?kind=movie";
    let (status, rows) = request(&router, "GET", path, Some(A), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rows["items"][0]["title"], "One movie");
    assert!(!rows.to_string().contains("private.invalid"));
    assert_eq!(request(&router, "GET", path, Some(C), None).await.1["items"][0]["title"], "Two movie");
    let mut events = app.events.subscribe();
    let (status, _) = request(&router, "PUT", "/api/v1/watch", Some(A),
        Some(json!({"kind":"movie","id":"same-id","watched":true}))).await;
    assert_eq!(status, StatusCode::OK);
    let event = events.try_recv().unwrap();
    assert_eq!(event.topic, "watch");
    assert_eq!(event.account, "one");
    assert_eq!(event.profile, Some(app.authenticate(A).unwrap().profile));
    assert_eq!(request(&router, "GET", path, Some(A), None).await.1["items"][0]["watched"], true);
    assert_eq!(request(&router, "GET", path, Some(B), None).await.1["items"][0]["watched"], false);
    assert_eq!(request(&router, "GET", path, Some(C), None).await.1["items"][0]["watched"], false);
    let _ = request(&router, "PUT", "/api/v1/watch", Some(A),
        Some(json!({"kind":"movie","id":"unknown","watched":true}))).await;
    assert!(events.try_recv().is_err());
    app.stop().await;
    drop(router);
    drop(app);
    // Reopen the same database through the existing migrations; watch persists.
    let db = iptv_library::Library::open(fixture.dir.join("library.sqlite")).unwrap();
    let key = iptv_library::portal_account_key("http://127.0.0.1:9/stalker_portal/server/load.php", "02:00:00:00:00:01");
    let profile = db.profile(&key, "Alice").unwrap();
    assert_eq!(db.watch_state(profile, "movie", "same-id").unwrap(), Some((0, true)));
}

#[tokio::test]
async fn refresh_uses_existing_provider_worker_and_keeps_committed_snapshot() {
    use axum::{extract::Query, routing::get, Json};
    use std::{collections::HashMap, sync::{Arc, Mutex}};
    let trace = Arc::new(Mutex::new(Vec::new()));
    let seen = trace.clone();
    let fixture_router = Router::new().route("/stalker_portal/server/load.php", get(
        move |Query(query): Query<HashMap<String, String>>| {
            let seen = seen.clone();
            async move {
                let action = query["action"].as_str();
                seen.lock().unwrap().push(action.to_owned());
                let js = match action {
                    "handshake" => json!({"token":"handshake-token","random":"fixture"}),
                    "get_profile" => json!({"token":"profile-token"}),
                    "get_categories" => json!([{"id":"4","title":"Movies"}]),
                    "get_ordered_list" => json!({"total_items":1,"max_page_items":1,"data":[{"id":"7","name":"Movie"}]}),
                    _ => panic!("unexpected fixture operation"),
                };
                Json(json!({"js":js}))
            }
        }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, fixture_router).await.unwrap(); });
    let fixture = Fixture::new();
    let app = App::new(fixture.config(&url)).unwrap();
    let router = api::router(app.clone());
    for category in [Value::Null, json!("4")] {
        assert_eq!(request(&router, "POST", "/api/v1/catalog/refresh", Some(A),
            Some(json!({"kind":"movie","category":category}))).await.0, StatusCode::OK);
    }
    assert_eq!(request(&router, "GET", "/api/v1/catalog?kind=movie", Some(B), None).await.1["items"][0]["title"], "Movie");
    assert_eq!(request(&router, "GET", "/api/v1/catalog?kind=movie", Some(C), None).await.1["items"], json!([]));
    assert_eq!(*trace.lock().unwrap(), ["handshake", "get_profile", "get_categories", "get_ordered_list"]);
    app.stop().await;
    server.abort();
}
