use iptv_core::{Command, Event, PortalSender, Store};
use iptv_providers::stalker::Config;
use tokio::sync::{mpsc, oneshot, Mutex, MutexGuard, Semaphore};
use std::sync::Arc;

pub struct Portal {
    pub key: String,
    pub label: String,
    config: Config,
    pub browser_media_origins: Vec<reqwest::Url>,
    pub commands: PortalSender,
    pub playback_slot: Arc<Semaphore>,
    pub saved_media: Mutex<()>,
    pub catalog_sync: Arc<Semaphore>,
    pub favorite_sync: tokio::sync::Notify,
    state: Mutex<Connection>,
}

pub struct Connection {
    pub connected: bool,
    events: mpsc::UnboundedReceiver<Event>,
}

impl Portal {
    pub fn new(key: String, label: String, config: Config, browser_media_origins: Vec<reqwest::Url>, store: Store) -> Self {
        let (commands, receiver) = mpsc::unbounded_channel();
        let (events, incoming) = mpsc::unbounded_channel();
        std::thread::Builder::new().name("iptv-portal".into())
            .spawn(move || iptv_core::worker_with_store(Some(store), receiver, events)).expect("portal worker");
        Self {
            key, label, config, browser_media_origins, commands,
            playback_slot: Arc::new(Semaphore::new(1)),
            saved_media: Mutex::new(()),
            catalog_sync: Arc::new(Semaphore::new(1)),
            favorite_sync: tokio::sync::Notify::new(),
            state: Mutex::new(Connection { connected: false, events: incoming }),
        }
    }

    pub fn try_lock(&self) -> Option<MutexGuard<'_, Connection>> {
        let lock=self.state.try_lock().ok();
        if lock.is_none() { iptv_core::diagnostics::log(format_args!("portal lock busy")); }
        lock
    }

    pub fn artwork_base(&self) -> &str {
        self.config.endpoint.as_str()
    }

    pub async fn lock(&self) -> MutexGuard<'_, Connection> {
        let _trace = iptv_core::diagnostics::Span::new("portal.lock_wait");
        self.state.lock().await
    }

    pub async fn connect(&self, state: &mut Connection, profile: i64) -> Result<(), String> {
        if state.connected {
            return Ok(());
        }
        let _trace = iptv_core::diagnostics::Span::new("portal.connect");
        self.commands.send(Command::Connect {
            config: self.config.clone(), account: self.key.clone(), profile,
        }).map_err(|_| "Portal worker unavailable")?;
        match state.events.recv().await {
            Some(Event::Connected { account, .. }) if account == self.key => {
                state.connected = true;
                Ok(())
            }
            _ => Err("Portal connection failed".into()),
        }
    }

    pub async fn shutdown(&self) {
        let (reply, done) = oneshot::channel();
        if self.commands.send(Command::Shutdown(reply)).is_ok() {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(10), done).await;
        }
    }
}
