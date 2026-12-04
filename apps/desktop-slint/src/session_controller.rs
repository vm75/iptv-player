//! Slint presentation/controller adapter for shared portal and profile services.
//! No widget or rendering types enter the core/library.
use crate::{player, profile_scope, AppWindow, ProfileRow, PortalRow};
use iptv_core::{Store, PortalSender, portal_settings::{PortalSettings, SavedPortal}};
use slint::ComponentHandle;
use std::{path::PathBuf, rc::Rc, sync::{Arc, Mutex, atomic::AtomicBool}};

pub(super) struct Context {
    pub portal_path: PathBuf,
    pub store: Option<Store>,
    pub portal: PortalSender,
    pub player: Option<Rc<player::PlayerHandle>>,
    pub active_account: Arc<Mutex<Option<String>>>,
    pub active_profile: Arc<Mutex<Option<i64>>>,
    pub connection_ready: Arc<AtomicBool>,
    pub transfers: Option<iptv_core::transfers::Transfers>,
    pub reset_scope: Rc<dyn Fn(&AppWindow)>,
}

fn busy(window: &AppWindow) -> bool {
    window.get_connection_pending() || window.get_profile_busy()
}

fn profile_busy(window: &AppWindow) -> bool {
    window.get_profile_busy() || window.get_active_profile_id().is_empty()
}

// Keep the editable representation separate from the persisted model; optional
// overrides are blank in the editor when provider defaults are requested.
#[derive(Default)]
struct AdvancedPortalFields {
    mag520: bool,
    signature: String,
    prehash: String,
    hw_version_2: String,
    adid: String,
    timezone: String,
    user_agent: String,
    hw_version: String,
    image_version: String,
    portal_version: String,
    media_user_agent: String,
}

impl AdvancedPortalFields {
    fn from_settings(settings: &PortalSettings) -> Self {
        Self {
            mag520: settings.mag520,
            signature: settings.signature.clone(),
            prehash: settings.prehash.clone(),
            hw_version_2: settings.hw_version_2.clone(),
            adid: settings.adid.clone(),
            timezone: settings.timezone.clone().unwrap_or_default(),
            user_agent: settings.user_agent.clone().unwrap_or_default(),
            hw_version: settings.hw_version.clone().unwrap_or_default(),
            image_version: settings.image_version.clone().unwrap_or_default(),
            portal_version: settings.portal_version.clone().unwrap_or_default(),
            media_user_agent: settings.media_user_agent.clone().unwrap_or_default(),
        }
    }

    fn show(self, window: &AppWindow) {
        window.set_portal_mag520(self.mag520);
        window.set_portal_signature(self.signature.into());
        window.set_portal_prehash(self.prehash.into());
        window.set_portal_hw_version_2(self.hw_version_2.into());
        window.set_portal_adid(self.adid.into());
        window.set_portal_timezone(self.timezone.into());
        window.set_portal_user_agent(self.user_agent.into());
        window.set_portal_hw_version(self.hw_version.into());
        window.set_portal_image_version(self.image_version.into());
        window.set_portal_portal_version(self.portal_version.into());
        window.set_portal_media_user_agent(self.media_user_agent.into());
    }

    fn read(window: &AppWindow) -> Self {
        Self {
            mag520: window.get_portal_mag520(),
            signature: window.get_portal_signature().to_string(),
            prehash: window.get_portal_prehash().to_string(),
            hw_version_2: window.get_portal_hw_version_2().to_string(),
            adid: window.get_portal_adid().to_string(),
            timezone: window.get_portal_timezone().to_string(),
            user_agent: window.get_portal_user_agent().to_string(),
            hw_version: window.get_portal_hw_version().to_string(),
            image_version: window.get_portal_image_version().to_string(),
            portal_version: window.get_portal_portal_version().to_string(),
            media_user_agent: window.get_portal_media_user_agent().to_string(),
        }
    }

    fn apply(self, settings: &mut PortalSettings) {
        // Preserve a legacy explicitly empty override on an unchanged edit.
        // Clearing a nonempty override restores the provider default.
        fn optional(value: String, previous: &Option<String>) -> Option<String> {
            if value.is_empty() && previous.as_deref() != Some("") {
                None
            } else {
                Some(value)
            }
        }
        settings.mag520 = self.mag520;
        settings.signature = self.signature;
        settings.prehash = self.prehash;
        settings.hw_version_2 = self.hw_version_2;
        settings.adid = self.adid;
        settings.timezone = optional(self.timezone, &settings.timezone);
        settings.user_agent = optional(self.user_agent, &settings.user_agent);
        settings.hw_version = optional(self.hw_version, &settings.hw_version);
        settings.image_version = optional(self.image_version, &settings.image_version);
        settings.portal_version = optional(self.portal_version, &settings.portal_version);
        settings.media_user_agent = optional(self.media_user_agent, &settings.media_user_agent);
    }
}

pub(super) fn show_settings(window: &AppWindow, settings: PortalSettings, new: bool) {
    AdvancedPortalFields::from_settings(&settings).show(window);
    window.set_portal_advanced_open(false);
    window.set_portal_new(new);
    window.set_portal_endpoint(settings.endpoint.into());
    window.set_portal_mac(settings.mac.into());
    window.set_portal_profile(if settings.profile.is_empty() { "Default".into() } else { settings.profile.into() });
    window.set_portal_serial(settings.serial.into());
    window.set_portal_device_id(settings.device_id.into());
    window.set_portal_device_id2(settings.device_id2.into());
    window.set_portal_error("".into());
    window.set_portal_remove_id("".into());
}

fn show_accounts(window: &AppWindow, accounts: Vec<SavedPortal>) {
    let rows = accounts.into_iter().map(|account| PortalRow {
        id: account.id.into(), title: account.title.into(), active: account.active,
    }).collect::<Vec<_>>();
    window.set_saved_portals(rows.as_slice().into());
}

fn job<T: Send + 'static>(
    window: &AppWindow,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
    complete: impl FnOnce(&AppWindow, Result<T, String>) + Send + 'static,
) {
    window.set_profile_busy(true);
    let weak = window.as_weak();
    let scope = profile_scope::Scope::capture();
    std::thread::spawn(move || {
        let result = work();
        scope.post(move || {
            if let Some(window) = weak.upgrade() {
                window.set_profile_busy(false);
                complete(&window, result);
            }
        });
    });
}

pub(super) fn install(window: &AppWindow, context: Context, mut events_rx: tokio::sync::mpsc::UnboundedReceiver<iptv_core::Event>) {
    let Context { portal_path, store, portal, player, active_account, active_profile,
        connection_ready, transfers, reset_scope } = context;
    let weak = window.as_weak();
    let connection_for_events = connection_ready.clone();
    let transfers_for_events = transfers.clone();
    let account_for_events = active_account.clone();
    std::thread::spawn(move || {
        while let Some(event) = events_rx.blocking_recv() {
            let weak = weak.clone();
            let connection = connection_for_events.clone();
            let transfers = transfers_for_events.clone();
            let current_account = account_for_events.clone();
            match event {
                iptv_core::Event::Connected { account, .. } => {
                    let _ = slint::invoke_from_event_loop(move || {
                        let Some(window) = weak.upgrade() else { return; };
                        if !window.get_connection_pending() ||
                            current_account.lock().ok().and_then(|value| value.clone()).as_deref() != Some(account.as_str()) {
                            return;
                        }
                        connection.store(true, std::sync::atomic::Ordering::Release);
                        if let Some(transfers) = &transfers { transfers.connected(account); }
                        window.set_connection_pending(false);
                        window.set_connection_label("Online".into());
                        window.set_status("Connected to portal.".into());
                        if matches!(window.get_active_screen().as_str(), "Live TV" | "Movies" | "TV Series" | "Categories" | "Favorites") {
                            window.invoke_navigate(window.get_active_screen());
                        }
                    });
                }
                iptv_core::Event::ConnectFailed(error) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        let Some(window) = weak.upgrade() else { return; };
                        if !window.get_connection_pending() { return; }
                        connection.store(false, std::sync::atomic::Ordering::Release);
                        if let Some(transfers) = &transfers { transfers.disconnected(); }
                        window.set_connection_pending(false);
                        window.set_connection_label("Offline".into());
                        window.set_status(format!("Offline — cached library available: {error}").into());
                    });
                }
                iptv_core::Event::Error(error) | iptv_core::Event::Details(error) => {
                    profile_scope::Scope::capture().post(move || {
                        if let Some(window) = weak.upgrade() { window.set_status(error.into()); }
                    });
                }
            }
        }
    });
    let profile_list_account = active_account.clone();
    let profile_list_store = store.clone();
    let profile_list_window = window.as_weak();
    window.on_load_profiles(move || {
        let Some(account) = profile_list_account.lock().ok().and_then(|value| value.clone()) else {
            if let Some(window) = profile_list_window.upgrade() {
                window.set_status("Configure a portal to manage its profiles.".into());
            }
            return;
        };
        let Some(store) = profile_list_store.clone() else { return; };
        let weak = profile_list_window.clone();
        let scope = profile_scope::Scope::capture();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|error| error.to_string())
                .and_then(|runtime| runtime.block_on(
                    store.run(move |db| db.profiles(&account).map_err(|error| error.to_string()))
                ));
            scope.post(move || {
                if let Some(window) = weak.upgrade() {
                    match result {
                        Ok(profiles) => {
                            let rows = profiles.into_iter().map(|profile| ProfileRow {
                                id: profile.id.to_string().into(),
                                title: profile.name.into(),
                            }).collect::<Vec<_>>();
                            window.set_profiles(rows.as_slice().into());
                        }
                        Err(error) => window.set_status(format!("Could not load profiles: {error}").into()),
                    }
                }
            });
        });
    });

    let accounts = iptv_core::portal_settings::PortalAccounts::new(portal_path.clone());
    let settings_path = portal_path.clone();
    let editor = window.as_weak();
    let accounts_for_editor = accounts.clone();
    window.on_configure_portal(move || {
        let Some(window) = editor.upgrade() else { return; };
        if busy(&window) { return; }
        let path = settings_path.clone();
        let accounts = accounts_for_editor.clone();
        job(&window, move || {
            let settings = PortalSettings::load(&path)?.unwrap_or_default();
            let rows = accounts.list()?;
            Ok((settings, rows))
        }, |window, result| match result {
            Ok((settings, rows)) => {
                let mut settings = settings;
                if !window.get_active_profile_id().is_empty() && settings.profile_id.is_some() {
                    settings.profile = window.get_active_profile_name().to_string();
                }
                show_settings(window, settings, false);
                show_accounts(window, rows);
                window.set_portal_editor_open(true);
            }
            Err(error) => window.set_status(format!("Could not open saved portals: {error}").into()),
        });
    });
    let new_editor = window.as_weak();
    window.on_new_portal(move || {
        if let Some(window) = new_editor.upgrade() {
            if !busy(&window) {
                show_settings(&window, PortalSettings::default(), true);
                window.set_portal_error("".into());
            }
        }
    });
    let save_path = portal_path.clone();
    let save_window = window.as_weak();
    let accounts_for_save = accounts.clone();
    window.on_save_portal(move |endpoint, mac, profile, serial, device_id, device_id2| {
        let Some(window) = save_window.upgrade() else { return; };
        if busy(&window) { return; }
        let path = save_path.clone();
        let accounts = accounts_for_save.clone();
        let new = window.get_portal_new();
        let advanced = AdvancedPortalFields::read(&window);
        let active_id = window.get_active_profile_id().parse::<i64>().ok();
        let active_name = window.get_active_profile_name().to_string();
        let fields = (endpoint.to_string(), mac.to_string(), profile.to_string(),
            serial.to_string(), device_id.to_string(), device_id2.to_string());
        job(&window, move || {
            let mut settings = if new { PortalSettings::default() } else {
                PortalSettings::load(&path)?.unwrap_or_default()
            };
            let endpoint = fields.0.trim();
            let mac = fields.1.trim();
            let profile = if fields.2.trim().is_empty() { "Default" } else { fields.2.trim() };
            settings.profile_id = if !new && settings.endpoint == endpoint && settings.mac == mac && active_name == profile {
                active_id
            } else { None };
            settings.endpoint = endpoint.to_owned();
            settings.mac = mac.to_owned();
            settings.profile = profile.to_owned();
            settings.serial = fields.3;
            settings.device_id = fields.4;
            settings.device_id2 = fields.5;
            advanced.apply(&mut settings);
            accounts.activate(&settings)
        }, |window, result| match result {
            Ok(()) => {
                window.set_portal_editor_open(false);
                window.invoke_connect_portal();
            }
            Err(error) => window.set_portal_error(format!("Could not save portal: {error}").into()),
        });
    });
    let select_window = window.as_weak();
    let accounts_for_select = accounts.clone();
    window.on_select_portal(move |id| {
        let Some(window) = select_window.upgrade() else { return; };
        if busy(&window) { return; }
        let accounts = accounts_for_select.clone();
        let id = id.to_string();
        job(&window, move || accounts.select(&id), |window, result| match result {
            Ok(()) => {
                window.set_portal_editor_open(false);
                window.invoke_connect_portal();
            }
            Err(error) => window.set_portal_error(format!("Could not select portal: {error}").into()),
        });
    });
    let remove_window = window.as_weak();
    let remove_player = player.clone();
    let remove_portal = portal.clone();
    let remove_account = active_account.clone();
    let remove_profile = active_profile.clone();
    let remove_connection = connection_ready.clone();
    let remove_transfers = transfers.clone();
    let remove_reset = reset_scope.clone();
    window.on_remove_portal(move |id| {
        let Some(window) = remove_window.upgrade() else { return; };
        if busy(&window) || window.get_portal_remove_id() != id { return; }
        // This callback is invoked only by the explicit confirmation button.
        let accounts = accounts.clone();
        let id = id.to_string();
        let scope = profile_scope::Scope::capture();
        let weak = window.as_weak();
        window.set_profile_busy(true);
        // The completion needs local (non-Send) player/reset handles. Use a local
        // future to receive the owned result from a worker thread.
        let (tx, rx) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let result = accounts.remove(&id).map(|active| (active, accounts.list()));
            let _ = tx.send(result);
        });
        let player = remove_player.clone();
        let portal = remove_portal.clone();
        let account = remove_account.clone();
        let profile = remove_profile.clone();
        let connected = remove_connection.clone();
        let transfers = remove_transfers.clone();
        let reset = remove_reset.clone();
        let _ = slint::spawn_local(async move {
            let result = rx.await.unwrap_or_else(|_| Err("Account worker unavailable".into()));
            if !scope.is_current() { return; }
            let Some(window) = weak.upgrade() else { return; };
            window.set_profile_busy(false);
            match result {
                Ok((active, rows)) => {
                    if active {
                        if let Some(player) = &player { player.stop_for_profile_change(); }
                        if let Some(transfers) = &transfers { transfers.disconnected(); }
                        connected.store(false, std::sync::atomic::Ordering::Release);
                        let _ = portal.send(iptv_core::Command::Disconnect);
                        if let Ok(mut current) = account.lock() { *current = None; }
                        if let Ok(mut current) = profile.lock() { *current = None; }
                        reset(&window);
                        window.set_active_profile_id("".into());
                        window.set_active_profile_name("Default".into());
                        window.set_account_label("No portal".into());
                        window.set_connection_label("Offline".into());
                        show_settings(&window, PortalSettings::default(), true);
                        window.set_portal_editor_open(true);
                    }
                    window.set_portal_remove_id("".into());
                    match rows {
                        Ok(rows) => {
                            show_accounts(&window, rows);
                            window.set_portal_error("Saved portal removed. Local library and downloads retained.".into());
                        }
                        Err(error) => window.set_portal_error(format!("Portal removed; could not refresh saved list: {error}").into()),
                    }
                }
                Err(error) => window.set_portal_error(format!("Could not remove portal: {error}").into()),
            }
        });
    });
    let create_profile_store = store.clone();
    let create_profile_account = active_account.clone();
    let create_profile_window = window.as_weak();
    window.on_create_profile(move |name| {
        if create_profile_window.upgrade().is_none_or(|window| profile_busy(&window)) { return; }
        if name.trim().is_empty() {
            if let Some(window) = create_profile_window.upgrade() {
                window.set_status("Profile name cannot be empty.".into());
            }
            return;
        }
        let Some(account) = create_profile_account
            .lock()
            .ok()
            .and_then(|value| value.clone())
        else {
            return;
        };
        let Some(store) = create_profile_store.clone() else {
            return;
        };
        let name = name.trim().to_owned();
        let weak = create_profile_window.clone();
        if let Some(window) = create_profile_window.upgrade() { window.set_profile_busy(true); }
        let scope = profile_scope::Scope::capture();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|e| e.to_string())
                .and_then(|runtime| {
                    runtime.block_on(
                        store.run(move |db| {
                            if db.profiles(&account).map_err(|e| e.to_string())?.iter().any(|row| row.name == name) {
                                return Err("A profile with that name already exists.".to_owned());
                            }
                            db.profile(&account, &name).map_err(|e| e.to_string())
                        }),
                    )
                });
            match result {
                Ok(_) => {
                    scope.post(move || {
                        if let Some(window) = weak.upgrade() {
                        window.set_profile_busy(false);
                            window.set_profile_name("".into());
                            window.invoke_load_profiles();
                            window.set_status("Profile created.".into());
                        }
                    });
                }
                Err(error) => {
                    scope.post(move || {
                        if let Some(window) = weak.upgrade() {
                        window.set_profile_busy(false);
                            window.set_status(format!("Could not create profile: {error}").into());
                        }
                    });
                }
            }
        });
    });
    let switch_path = portal_path.clone();
    let switch_window = window.as_weak();
    let player_for_switch = player.clone();
    let switch_account_state = active_account.clone();
    let switch_profile_state = active_profile.clone();
    let switch_store = store.clone();
    let reset_for_switch = reset_scope.clone();
    window.on_switch_profile(move |id, name| {
        let Some(window) = switch_window.upgrade() else { return; };
        if profile_busy(&window) { return; }
        let Ok(profile) = id.parse::<i64>() else { return; };
        if switch_profile_state.lock().ok().and_then(|value| *value) == Some(profile) {
            window.set_profile_selector_open(false);
            window.invoke_navigate("Home".into());
            return;
        }
        let Some(account) = switch_account_state.lock().ok().and_then(|value| value.clone()) else { return; };
        let Some(store) = switch_store.clone() else { return; };
        let path = switch_path.clone();
        let expected_name = name.to_string();
        let saved_name = expected_name.clone();
        let scope = profile_scope::Scope::capture();
        let weak = window.as_weak();
        window.set_profile_busy(true);
        let (tx, rx) = tokio::sync::oneshot::channel();
        std::thread::spawn(move || {
            let result = (|| {
                let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
                let account_for_db = account.clone();
                let valid = runtime.block_on(store.run(move |db| {
                    db.profiles(&account_for_db).map(|rows| rows.iter().any(|row| row.id == profile && row.name == expected_name))
                }))?;
                if !valid { return Err("Profile no longer belongs to the selected account.".into()); }
                let mut settings = PortalSettings::load(&path)?.ok_or("Portal settings are missing.")?;
                let config = settings.config().map_err(|error| error.to_string())?;
                let endpoint = config.portal_endpoint().map_err(|error| error.to_string())?;
                if iptv_library::portal_account_key(endpoint.as_str(), &config.mac) != account {
                    return Err("Saved portal changed; reconnect before switching profiles.".into());
                }
                settings.profile = saved_name;
                settings.profile_id = Some(profile);
                settings.save(&path)
            })();
            let _ = tx.send(result);
        });
        let player = player_for_switch.clone();
        let state = switch_profile_state.clone();
        let reset = reset_for_switch.clone();
        let _ = slint::spawn_local(async move {
            let result = rx.await.unwrap_or_else(|_| Err("Profile worker unavailable".into()));
            if !scope.is_current() { return; }
            let Some(window) = weak.upgrade() else { return; };
            window.set_profile_busy(false);
            if let Err(error) = result {
                window.set_status(format!("Could not switch profile: {error}").into());
                return;
            }
            if let Some(player) = &player { player.stop_for_profile_change(); }
            reset(&window);
            if let Ok(mut current) = state.lock() { *current = Some(profile); }
            window.set_active_profile_name(name);
            window.set_active_profile_id(profile.to_string().into());
            window.set_status("Profile switched.".into());
            window.invoke_navigate("Home".into());
        });
    });
    let rename_store = store.clone();
    let rename_account = active_account.clone();
    let rename_active = active_profile.clone();
    let rename_path = portal_path.clone();
    let rename_window = window.as_weak();
    window.on_rename_profile(move |id, name| {
        if rename_window.upgrade().is_none_or(|window| profile_busy(&window)) { return; }
        let Some(account) = rename_account.lock().ok().and_then(|value| value.clone()) else {
            return;
        };
        let Ok(id) = id.parse::<i64>() else { return };
        if name.trim().is_empty() {
            if let Some(window) = rename_window.upgrade() {
                window.set_status("Profile name cannot be empty.".into());
            }
            return;
        }
        let Some(store) = rename_store.clone() else {
            return;
        };
        let persist_active = rename_active.lock().ok().and_then(|value| *value) == Some(id);
        let name = name.trim().to_owned();
        let persisted_name = name.clone();
        let path = rename_path.clone();
        let weak = rename_window.clone();
        if let Some(window) = rename_window.upgrade() { window.set_profile_busy(true); }
        let scope = profile_scope::Scope::capture();
        std::thread::spawn(move || {
            let result = (|| {
                let mut saved = if persist_active {
                    let mut settings = PortalSettings::load(&path)?.ok_or("Portal settings are missing")?;
                    let config = settings.config().map_err(|error| error.to_string())?;
                    let endpoint = config.portal_endpoint().map_err(|error| error.to_string())?;
                    if iptv_library::portal_account_key(endpoint.as_str(), &config.mac) != account {
                        return Err("Saved portal changed; reconnect before renaming.".to_owned());
                    }
                    // If the later compatibility-name write fails, Slint can
                    // still restore this exact ID and its actual database name.
                    if settings.profile_id != Some(id) {
                        settings.profile_id = Some(id);
                        settings.save(&path)?;
                    }
                    Some(settings)
                } else { None };
                let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
                runtime.block_on(store.run(move |db| db.rename_profile(&account, id, &name)))?;
                let warning = if let Some(settings) = saved.as_mut() {
                    settings.profile = persisted_name.clone();
                    settings.save(&path).err()
                } else { None };
                Ok::<_, String>(warning)
            })();
            scope.post(move || {
                if let Some(window) = weak.upgrade() {
                        window.set_profile_busy(false);
                    match result {
                        Ok(warning) => {
                            if persist_active {
                                window.set_active_profile_name(persisted_name.into());
                            }
                            window.set_profile_name("".into());
                            window.invoke_load_profiles();
                            window.set_status(match warning {
                                Some(error) => format!("Profile renamed; compatibility settings update failed: {error}").into(),
                                None => "Profile renamed.".into(),
                            });
                        }
                        Err(error) => {
                            window.set_status(format!("Could not rename profile: {error}").into())
                        }
                    }
                }
            });
        });
    });
    let confirm_delete_window = window.as_weak();
    window.on_confirm_delete_profile(move |id| {
        if let Some(window) = confirm_delete_window.upgrade() {
            window.set_delete_profile_id(id);
            window.set_delete_profile_confirm_open(true);
        }
    });
    let delete_store = store.clone();
    let delete_account = active_account.clone();
    let delete_active = active_profile.clone();
    let delete_window = window.as_weak();
    window.on_delete_profile(move |id| {
        if delete_window.upgrade().is_none_or(|window| profile_busy(&window)) { return; }
        let Some(account) = delete_account.lock().ok().and_then(|value| value.clone()) else {
            return;
        };
        let Some(active) = delete_active.lock().ok().and_then(|value| *value) else {
            return;
        };
        let Ok(id) = id.parse::<i64>() else { return };
        let Some(store) = delete_store.clone() else {
            return;
        };
        let weak = delete_window.clone();
        if let Some(window) = delete_window.upgrade() { window.set_profile_busy(true); }
        let scope = profile_scope::Scope::capture();
        std::thread::spawn(move || {
            let result = tokio::runtime::Runtime::new()
                .map_err(|e| e.to_string())
                .and_then(|runtime| {
                    runtime.block_on(store.run(move |db| {
                        db.delete_profile(&account, id, active)
                            .map_err(|e| e.to_string())
                    }))
                });
            scope.post(move || {
                if let Some(window) = weak.upgrade() {
                        window.set_profile_busy(false);
                    match result {
                        Ok(()) => {
                            window.invoke_load_profiles();
                            window.set_status("Profile deleted.".into());
                        }
                        Err(error) => {
                            window.set_status(format!("Could not delete profile: {error}").into())
                        }
                    }
                }
            });
        });
    });
    let path = portal_path.clone();
    let status = window.as_weak();
    let store_for_connect = store.clone();
    let portal_for_connect = portal.clone();
    let player_for_connect = player.clone();
    let account_for_connect = active_account.clone();
    let profile_for_connect = active_profile.clone();
    let connection_for_connect = connection_ready.clone();
    let transfers_for_connect = transfers.clone();
    let reset_for_connect = reset_scope.clone();
    window.on_connect_portal(move || {
        let Some(window) = status.upgrade() else { return; };
        if busy(&window) { return; }
        let Some(store) = store_for_connect.clone() else {
            window.set_status("Library unavailable".into());
            return;
        };
        if let Some(player) = &player_for_connect { player.stop_for_profile_change(); }
        connection_for_connect.store(false, std::sync::atomic::Ordering::Release);
        if let Some(transfers) = &transfers_for_connect { transfers.disconnected(); }
        let _ = portal_for_connect.send(iptv_core::Command::Disconnect);
        reset_for_connect(&window);
        if let Ok(mut current) = account_for_connect.lock() { *current = None; }
        if let Ok(mut current) = profile_for_connect.lock() { *current = None; }
        window.set_active_profile_id("".into());
        window.set_active_profile_name("Default".into());
        window.set_account_label("No portal".into());
        window.set_connection_pending(true);
        window.set_connection_label("Connecting…".into());
        window.set_status("Opening cached profile…".into());
        let path = path.clone();
        let portal = portal_for_connect.clone();
        let weak = status.clone();
        let account_state = account_for_connect.clone();
        let profile_state = profile_for_connect.clone();
        let scope = profile_scope::Scope::capture();
        std::thread::spawn(move || {
            let result = (|| {
                let settings = PortalSettings::load(&path)?.ok_or("Portal settings are not configured")?;
                let config = settings.config().map_err(|error| error.to_string())?;
                let endpoint = config.portal_endpoint().map_err(|error| error.to_string())?;
                let account = iptv_library::portal_account_key(endpoint.as_str(), &config.mac);
                let name = if settings.profile.trim().is_empty() { "Default".to_owned() } else { settings.profile.trim().to_owned() };
                let host = endpoint.host_str().unwrap_or("Portal");
                let account_label = config.mac.get(12..).filter(|suffix| suffix.len() == 5)
                    .map_or_else(|| host.to_owned(), |suffix| format!("{host} · …{suffix}"));
                let account_for_db = account.clone();
                let saved_profile = settings.profile_id;
                let runtime = tokio::runtime::Runtime::new().map_err(|error| error.to_string())?;
                let selected = runtime.block_on(store.run(move |db| {
                    db.resolve_profile(&account_for_db, saved_profile, &name)
                }))?;
                Ok::<_, String>((config, account, account_label, selected.name, selected.id))
            })();
            scope.post(move || {
                let Some(window) = weak.upgrade() else { return; };
                match result {
                    Ok((config, account, label, name, profile)) => {
                        if let Ok(mut current) = account_state.lock() { *current = Some(account.clone()); }
                        if let Ok(mut current) = profile_state.lock() { *current = Some(profile); }
                        window.set_active_profile_name(name.into());
                        window.set_active_profile_id(profile.to_string().into());
                        window.set_account_label(label.into());
                        window.invoke_navigate(window.get_active_screen());
                        if portal.send(iptv_core::Command::Connect { config, account, profile }).is_err() {
                            window.set_connection_pending(false);
                            window.set_connection_label("Offline".into());
                            window.set_status("Portal worker is unavailable; cached library available.".into());
                        }
                    }
                    Err(error) => {
                        window.set_connection_pending(false);
                        window.set_connection_label("Offline".into());
                        window.set_status(error.into());
                    }
                }
            });
        });
    });

}

#[cfg(test)]
mod portal_editor_tests {
    use super::*;

    #[test]
    fn advanced_fields_round_trip_without_changing_existing_settings() {
        let mut settings = PortalSettings {
            endpoint: "https://portal.invalid/stalker_portal/".into(),
            mac: "02:00:00:00:00:01".into(),
            profile: "Family".into(),
            profile_id: Some(42),
            mag520: true,
            signature: "fixture-signature".into(),
            prehash: "fixture-prehash".into(),
            hw_version_2: "fixture-hw_version_2".into(),
            adid: "fixture-adid".into(),
            timezone: Some("fixture-timezone".into()),
            user_agent: Some("fixture-user_agent".into()),
            hw_version: Some("fixture-hw_version".into()),
            image_version: Some("fixture-image_version".into()),
            portal_version: Some("fixture-portal_version".into()),
            media_user_agent: Some("fixture-media_user_agent".into()),
            ..Default::default()
        };
        let before = serde_json::to_value(&settings).unwrap();
        AdvancedPortalFields::from_settings(&settings).apply(&mut settings);
        assert_eq!(serde_json::to_value(&settings).unwrap(), before);

        // New accounts must not inherit credentials or overrides.
        let mut new_settings = PortalSettings::default();
        AdvancedPortalFields::default().apply(&mut new_settings);
        assert_eq!(
            serde_json::to_value(new_settings).unwrap(),
            serde_json::to_value(PortalSettings::default()).unwrap()
        );
    }

    #[test]
    fn advanced_edits_clear_overrides_and_preserve_disabled_device_credentials() {
        let mut settings = PortalSettings {
            mag520: true,
            signature: "fixture-signature".into(),
            timezone: Some("America/Los_Angeles".into()),
            user_agent: Some(String::new()),
            ..Default::default()
        };
        let mut fields = AdvancedPortalFields::from_settings(&settings);
        fields.mag520 = false;
        fields.timezone.clear();
        fields.media_user_agent = "fixture-media-agent".into();
        fields.apply(&mut settings);
        assert!(!settings.mag520);
        assert_eq!(settings.signature, "fixture-signature");
        assert_eq!(settings.timezone, None);
        assert_eq!(settings.user_agent.as_deref(), Some(""));
        assert_eq!(settings.media_user_agent.as_deref(), Some("fixture-media-agent"));
    }
}
