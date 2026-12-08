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
                    "get_ordered_list" if query.contains_key("movie_id") => json!({"total_items":1,"max_page_items":1,"data":[{"id":"8","is_file":true,"cmd":"/media/file_8.mpg"}]}),
                    "get_ordered_list" => json!({"total_items":1,"max_page_items":1,"data":[{"id":"7","name":"Movie"}]}),
                    "get_movie_details" => json!({"name":"Movie","plot":"Fixture description","cmd":"secret"}),
                    "create_link" => json!({"cmd":"ffmpeg https://media.invalid/movie?token=fixture"}),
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
    let (status, details) = request(&router, "GET", "/api/v1/details?kind=movie&id=7", Some(A), None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(details["details"].as_str().unwrap().contains("Fixture description"));
    assert!(!details.to_string().contains("secret"));
    assert_eq!(request(&router,"GET","/api/v1/search?q=Movie",Some(A),None).await.1["items"][0]["id"], "7");
    assert_eq!(request(&router,"PUT","/api/v1/favorites",Some(A),Some(json!({"kind":"movie","id":"7","value":true}))).await.0, StatusCode::OK);
    assert_eq!(request(&router,"GET","/api/v1/favorites",Some(B),None).await.1,json!([]));
    let (status, session) = request(&router,"POST","/api/v1/playback",Some(A),Some(json!({"kind":"movie","id":"7"}))).await;
    assert_eq!(status,StatusCode::OK);
    assert_eq!(session["url"],"https://media.invalid/movie?token=fixture");
    let path=format!("/api/v1/playback/{}",session["id"].as_i64().unwrap());
    let progress=json!({"position":45,"duration":100,"played":40});
    assert_eq!(request(&router,"PUT",&path,Some(B),Some(progress.clone())).await.0,StatusCode::NOT_FOUND);
    assert_eq!(request(&router,"PUT",&path,Some(C),Some(progress.clone())).await.0,StatusCode::NOT_FOUND);
    assert_eq!(request(&router,"POST","/api/v1/playback",Some(A),Some(json!({"kind":"movie","id":"7"}))).await.0,StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(request(&router,"POST","/api/v1/playback",Some(B),Some(json!({"kind":"movie","id":"7"}))).await.0,StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(request(&router,"GET",&path,Some(B),None).await.0,StatusCode::NOT_FOUND);
    assert_eq!(request(&router,"GET",&path,Some(A),None).await.1["id"],session["id"]);
    assert_eq!(request(&router,"PUT",&path,Some(A),Some(progress)).await.0,StatusCode::OK);
    assert_eq!(request(&router,"DELETE",&path,Some(A),None).await.0,StatusCode::OK);
    assert_eq!(request(&router,"DELETE",&path,Some(A),None).await.0,StatusCode::NOT_FOUND);
    assert_eq!(request(&router,"GET","/api/v1/watch?kind=movie&id=7",Some(A),None).await.1["position"],45);
    assert_eq!(request(&router,"GET","/api/v1/watch?kind=movie&id=7",Some(B),None).await.1["position"],0);
    assert_eq!(request(&router,"GET","/api/v1/history",Some(A),None).await.1[0]["item"]["id"],"7");
    let (status, resumed)=request(&router,"POST","/api/v1/playback",Some(A),Some(json!({"kind":"movie","id":"7"}))).await;
    assert_eq!(status,StatusCode::OK);
    assert_eq!(resumed["resume"],45);
    let path=format!("/api/v1/playback/{}",resumed["id"].as_i64().unwrap());
    assert_eq!(request(&router,"DELETE",&path,Some(A),None).await.0,StatusCode::OK);
    assert_eq!(*trace.lock().unwrap(), ["handshake", "get_profile", "get_categories", "get_ordered_list",
        "get_movie_details","get_ordered_list","create_link","get_ordered_list","create_link"]);
    app.stop().await;
    server.abort();
}

#[tokio::test]
async fn websocket_filters_account_and_profile_and_reconnects() {
    use tokio::{io::{AsyncReadExt,AsyncWriteExt},net::TcpStream,time::{timeout,Duration}};
    async fn open(addr: std::net::SocketAddr,token:&str,origin:bool)->(TcpStream,String){
        let mut stream=TcpStream::connect(addr).await.unwrap();
        let origin_header=if origin {"Origin: https://untrusted.invalid\r\n"}else{""};
        let req=format!("GET /api/v1/events HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n{origin_header}\r\n");
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut header=Vec::new();
        while !header.ends_with(b"\r\n\r\n"){
            header.push(timeout(Duration::from_secs(5),stream.read_u8()).await.unwrap().unwrap());
            assert!(header.len()<8192);
        }
        (stream,String::from_utf8(header).unwrap())
    }
    async fn event(stream:&mut TcpStream)->Value{
        timeout(Duration::from_secs(5),async{
            let op=stream.read_u8().await.unwrap();
            assert_eq!(op,0x81);
            let len=stream.read_u8().await.unwrap();
            assert_eq!(len&0x80,0);
            let len=if len==126{stream.read_u16().await.unwrap() as usize}else{len as usize};
            assert!(len<4096);
            let mut bytes=vec![0;len];
            stream.read_exact(&mut bytes).await.unwrap();
            serde_json::from_slice(&bytes).unwrap()
        }).await.unwrap()
    }
    let fixture=Fixture::new();
    let app=App::new(fixture.config("http://127.0.0.1:9")).unwrap();
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr=listener.local_addr().unwrap();
    let router=api::router(app.clone());
    let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
    assert!(open(addr,A,true).await.1.starts_with("HTTP/1.1 403"));
    assert!(open(addr,"invalid",false).await.1.starts_with("HTTP/1.1 401"));
    let (mut a,head)=open(addr,A,false).await;
    assert!(head.starts_with("HTTP/1.1 101"));
    let (mut b,head)=open(addr,B,false).await;
    assert!(head.starts_with("HTTP/1.1 101"));
    let profile=app.authenticate(A).unwrap().profile;
    app.events.publish("two".into(),None,"other_account");
    app.events.publish("one".into(),Some(profile),"watch");
    app.events.publish("one".into(),None,"catalog");
    assert_eq!(event(&mut a).await["topic"],"watch");
    assert_eq!(event(&mut a).await["topic"],"catalog");
    assert_eq!(event(&mut b).await["topic"],"catalog");
    drop(a);
    let (mut a,head)=open(addr,A,false).await;
    assert!(head.starts_with("HTTP/1.1 101"));
    app.events.publish("one".into(),Some(profile),"watch");
    assert_eq!(event(&mut a).await["topic"],"watch");
    app.stop().await;
    server.abort();
}
