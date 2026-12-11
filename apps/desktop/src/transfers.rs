use crate::{
    catalog::Catalog, picker::string_rows, player::Player, portal_settings::PortalSettings, Store,
};
use gtk::{glib, prelude::*};
use media_hub_core::{transfers::Transfers, Selection};
use media_hub_library::{Transfer, TransferState};
use std::{cell::RefCell, path::Path, rc::Rc, time::Duration};

pub fn enqueue(transfers: &Result<Transfers, String>, catalog: &Rc<Catalog>, selection: Selection) {
    let transfers = match transfers {
        Ok(transfers) => transfers.clone(),
        Err(error) => return catalog.activity.set_text(error),
    };
    let Some(account) = catalog.account() else {
        return catalog
            .activity
            .set_text("Connect to a portal to select media.");
    };
    let activity = catalog.activity.clone();
    let live = selection.is_live();
    glib::spawn_future_local(async move {
        match transfers.enqueue(account, selection).await {
            Ok(_) if live => {
                activity.set_text("Recording requested. Open Downloads to stop and save it.")
            }
            Ok(_) => activity.set_text("Open Downloads to see the status of this title."),
            Err(error) => activity.set_text(&error),
        }
    });
}

pub fn open(
    parent: &gtk::ApplicationWindow,
    transfers: &Transfers,
    catalog: &Catalog,
    store: Store,
    player: Option<Rc<Player>>,
    settings_path: &Path,
) {
    let scope = if let (Some(account), Some(profile)) = (catalog.account(), catalog.profile()) {
        Ok((account, Some(profile), String::new()))
    } else {
        offline_scope(settings_path).map(|(account, name)| (account, None, name))
    };
    let (account, profile, name) = match scope {
        Ok(scope) => scope,
        Err(error) => return catalog.activity.set_text(&error),
    };
    let window = gtk::Window::builder()
        .title("Downloads and recordings")
        .transient_for(parent)
        .modal(true)
        .destroy_with_parent(true)
        .default_width(660)
        .default_height(420)
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
    content.set_margin_top(12);
    content.set_margin_bottom(12);
    content.set_margin_start(12);
    content.set_margin_end(12);
    let model = gtk::StringList::new(&[]);
    let selected = gtk::SingleSelection::new(Some(model.clone()));
    selected.set_autoselect(false);
    selected.set_can_unselect(true);
    let list = gtk::ListView::builder()
        .model(&selected)
        .factory(&string_rows())
        .build();
    content.append(
        &gtk::ScrolledWindow::builder()
            .child(&list)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build(),
    );
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let play = gtk::Button::with_label("Play saved file");
    let stop = gtk::Button::with_label("Cancel");
    let retry = gtk::Button::with_label("Retry download");
    let remove = gtk::Button::with_label("Remove…");
    for button in [&play, &stop, &retry, &remove] {
        button.set_sensitive(false);
        actions.append(button);
    }
    content.append(&actions);
    let status = gtk::Label::builder().wrap(true).xalign(0.0).build();
    content.append(&status);
    window.set_child(Some(&content));

    let panel = Rc::new(Panel {
        transfers: transfers.clone(),
        store,
        account,
        profile,
        name,
        player,
        status,
        model,
        selected,
        jobs: RefCell::new(Vec::new()),
        window: window.downgrade(),
    });
    let update_buttons = {
        let panel = Rc::downgrade(&panel);
        let (play, stop, retry, remove) = (
            play.downgrade(),
            stop.downgrade(),
            retry.downgrade(),
            remove.downgrade(),
        );
        move || {
            let (Some(panel), Some(play), Some(stop), Some(retry), Some(remove)) = (
                panel.upgrade(),
                play.upgrade(),
                stop.upgrade(),
                retry.upgrade(),
                remove.upgrade(),
            ) else {
                return;
            };
            let job = panel.selected_job();
            play.set_sensitive(
                panel.player.is_some()
                    && job
                        .as_ref()
                        .is_some_and(|j| j.state == TransferState::Complete),
            );
            let recording = job
                .as_ref()
                .is_some_and(|j| j.target.kind() == "live" && j.state == TransferState::Running);
            stop.set_label(if recording {
                "Stop and save recording"
            } else {
                "Cancel"
            });
            stop.set_sensitive(job.as_ref().is_some_and(|j| {
                matches!(j.state, TransferState::Queued | TransferState::Running)
            }));
            retry.set_sensitive(job.as_ref().is_some_and(|j| {
                j.target.kind() != "live"
                    && matches!(j.state, TransferState::Failed | TransferState::Canceled)
            }));
            remove.set_sensitive(job.as_ref().is_some_and(|j| {
                matches!(
                    j.state,
                    TransferState::Complete | TransferState::Failed | TransferState::Canceled
                )
            }));
        }
    };
    panel.selected.connect_selected_notify({
        let update_buttons = update_buttons.clone();
        move |_| update_buttons()
    });
    for (button, action) in [
        (&play, Action::Play),
        (&stop, Action::Stop),
        (&retry, Action::Retry),
        (&remove, Action::Remove),
    ] {
        let weak = Rc::downgrade(&panel);
        button.connect_clicked(move |_| {
            if let Some(panel) = weak.upgrade() {
                panel.activate(action);
            }
        });
    }
    list.connect_activate({
        let play = play.downgrade();
        move |_, _| {
            if let Some(play) = play.upgrade().filter(|button| button.is_sensitive()) {
                play.emit_clicked();
            }
        }
    });
    let task = glib::spawn_future_local(async move {
        loop {
            match panel.transfers.list(panel.account.clone()).await {
                Ok(jobs) => panel.refresh(jobs),
                Err(error) => panel.status.set_text(&error),
            }
            update_buttons();
            glib::timeout_future(Duration::from_secs(1)).await;
        }
    });
    window.connect_destroy(move |_| task.abort());
    window.present();
}

fn offline_scope(path: &Path) -> Result<(String, String), String> {
    let settings = PortalSettings::load(path)
        .map_err(|error| error.to_string())?
        .ok_or("Save portal settings to open the local downloads for that portal.")?;
    let config = settings.config().map_err(|error| error.to_string())?;
    let endpoint = config
        .portal_endpoint()
        .map_err(|error| error.to_string())?;
    Ok((media_hub_library::portal_account_key(endpoint.as_str(), &config.mac), settings.profile))
}

struct Panel {
    transfers: Transfers,
    store: Store,
    account: String,
    profile: Option<i64>,
    name: String,
    player: Option<Rc<Player>>,
    status: gtk::Label,
    model: gtk::StringList,
    selected: gtk::SingleSelection,
    jobs: RefCell<Vec<Transfer>>,
    window: glib::WeakRef<gtk::Window>,
}

#[derive(Clone, Copy)]
enum Action {
    Play,
    Stop,
    Retry,
    Remove,
}

impl Panel {
    fn selected_job(&self) -> Option<Transfer> {
        self.jobs
            .borrow()
            .get(self.selected.selected() as usize)
            .cloned()
    }

    fn refresh(&self, jobs: Vec<Transfer>) {
        let selected_id = self.selected_job().map(|job| job.id);
        if *self.jobs.borrow() == jobs {
            return;
        }
        let labels: Vec<_> = jobs.iter().map(label).collect();
        let rows: Vec<_> = labels.iter().map(String::as_str).collect();
        let index = jobs.iter().position(|job| Some(job.id) == selected_id);
        self.jobs.replace(jobs);
        self.model.splice(0, self.model.n_items(), &rows);
        self.selected
            .set_selected(index.map_or(gtk::INVALID_LIST_POSITION, |i| i as u32));
    }

    fn activate(self: &Rc<Self>, action: Action) {
        let Some(job) = self.selected_job() else {
            return;
        };
        if matches!(action, Action::Remove) && job.state == TransferState::Complete {
            let Some(window) = self.window.upgrade() else {
                return;
            };
            let dialog = gtk::MessageDialog::builder()
                .transient_for(&window)
                .modal(true)
                .destroy_with_parent(true)
                .message_type(gtk::MessageType::Question)
                .text("Delete the saved media file?")
                .secondary_text(&job.title)
                .build();
            dialog.add_button("Cancel", gtk::ResponseType::Cancel);
            dialog.add_button("Delete file", gtk::ResponseType::Accept);
            dialog.set_default_response(gtk::ResponseType::Cancel);
            let panel = self.clone();
            dialog.connect_response(move |dialog, response| {
                if response == gtk::ResponseType::Accept {
                    panel.run(Action::Remove, job.id);
                }
                dialog.close();
            });
            dialog.present();
        } else {
            self.run(action, job.id);
        }
    }

    fn run(self: &Rc<Self>, action: Action, id: i64) {
        let panel = self.clone();
        panel.status.set_text("");
        glib::spawn_future_local(async move {
            let account = panel.account.clone();
            let result = match action {
                Action::Play => panel.play(id).await,
                Action::Stop => panel.transfers.stop(account, id).await,
                Action::Retry => panel.transfers.retry(account, id).await,
                Action::Remove => panel.transfers.remove(account, id).await,
            };
            if let Err(error) = result {
                panel.status.set_text(&error);
            }
        });
    }

    async fn play(&self, id: i64) -> Result<(), String> {
        let player = self
            .player
            .as_ref()
            .ok_or("The media player is unavailable.")?;
        let (selection, path) = self.transfers.offline(self.account.clone(), id).await?;
        let profile = match self.profile {
            Some(profile) => profile,
            None => {
                let (account, name) = (self.account.clone(), self.name.clone());
                self.store
                    .run(move |db| db.profile(&account, &name))
                    .await?
            }
        };
        if let Some(window) = self.window.upgrade().filter(|window| window.is_visible()) {
            player.play_local(profile, selection, path);
            window.close();
        }
        Ok(())
    }
}

fn label(job: &Transfer) -> String {
    let state = match job.state {
        TransferState::Queued => "Queued",
        TransferState::Running if job.target.kind() == "live" => "Recording",
        TransferState::Running => "Downloading",
        TransferState::Stopping => "Stopping",
        TransferState::Complete => "Saved",
        TransferState::Failed => "Failed",
        TransferState::Canceled => "Canceled",
    };
    let size = if job.bytes > 0 {
        format!(" · {:.1} MiB", job.bytes as f64 / 1_048_576.0)
    } else {
        String::new()
    };
    let error = job
        .error
        .as_ref()
        .map_or(String::new(), |error| format!(" · {error}"));
    format!("{} — {state}{size}{error}", job.title)
}

#[cfg(test)]
mod tests {
    use super::*;
    use media_hub_core::playback::{PlaybackEngine, PlaybackPhase};
    use media_hub_library::{Library, TransferTarget};
    use std::{fs, process::Command, time::Instant};

    #[test]
    #[ignore = "requires a GTK display, FFmpeg and GStreamer video plugins"]
    fn plays_saved_episode_from_downloads_with_portal_disconnected() {
        gtk::init().unwrap();
        gst::init().unwrap();
        let root = std::env::temp_dir().join(format!("media-hub-desktop-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let settings = root.join("portal.json");
        fs::write(
            &settings,
            serde_json::json!({
                "endpoint": "http://127.0.0.1:1/server/load.php",
                "mac": "00:00:00:00:00:00", "serial": "", "device_id": "", "device_id2": "",
                "signature": "", "prehash": "", "hw_version_2": "", "adid": "",
                "profile": "Fixture", "mag520": false,
            })
            .to_string(),
        )
        .unwrap();
        let (account, profile_name) = offline_scope(&settings).unwrap();
        let target = TransferTarget::Episode {
            movie: "10".into(),
            season: "20".into(),
            episode: "30".into(),
            number: Some("2".into()),
        };
        let mut library = Library::memory().unwrap();
        let id = library
            .enqueue_transfer(&account, &target, "Saved episode")
            .unwrap()
            .unwrap();
        let path = root.join(format!("{id}.mkv"));
        assert!(Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=128x96:rate=25",
                "-t",
                "12",
                "-c:v",
                "mpeg2video"
            ])
            .arg(&path)
            .status()
            .unwrap()
            .success());
        library.claim_transfer(&account, false).unwrap();
        library
            .finish_transfer(
                &account,
                id,
                fs::metadata(&path).unwrap().len() as i64,
                None,
                false,
                || Ok(()),
            )
            .unwrap();
        let profile = library.profile(&account, &profile_name).unwrap();
        library
            .progress(profile, "episode", &target.media_id(), 3, 12, false)
            .unwrap();

        let store = Store::new(library);
        let (portal, mut requests) = tokio::sync::mpsc::unbounded_channel();
        let transfers = Transfers::open(root.clone(), store.clone(), portal.clone()).unwrap();
        let window = gtk::ApplicationWindow::builder().build();
        let catalog = Catalog::new(&window, store.clone(), portal.clone());
        let picture = gtk::Picture::new();
        let info = gtk::Label::new(None);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&picture);
        content.append(&info);
        window.set_child(Some(&content));
        window.present();
        let player = Player::new(&picture, &info, portal, store.clone()).unwrap();
        open(
            &window,
            &transfers,
            &catalog,
            store.clone(),
            Some(player.clone()),
            &settings,
        );
        let dialog = gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|widget| widget.downcast::<gtk::Window>().ok())
            .find(|window| window.title().as_deref() == Some("Downloads and recordings"))
            .unwrap();
        let body = dialog.child().unwrap().downcast::<gtk::Box>().unwrap();
        let scroll = body
            .first_child()
            .unwrap()
            .downcast::<gtk::ScrolledWindow>()
            .unwrap();
        let list = scroll.child().unwrap().downcast::<gtk::ListView>().unwrap();
        let selected = list
            .model()
            .unwrap()
            .downcast::<gtk::SingleSelection>()
            .unwrap();
        wait(|| selected.n_items() == 1);
        selected.set_selected(0);
        let play = scroll
            .next_sibling()
            .unwrap()
            .first_child()
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap();
        assert!(play.is_sensitive());
        play.emit_clicked();
        wait(|| {
            player.phase() == PlaybackPhase::Playing && player.status().position.unwrap_or(0) >= 5
        });
        assert!(!dialog.is_visible());
        assert!(player.status().seekable);
        assert_eq!(player.current().unwrap().1.entry.item.id, target.media_id());
        assert!(!player.can_navigate());
        player.stop();
        window.close();
        glib::MainContext::default().block_on(transfers.shutdown());
        let state = glib::MainContext::default()
            .block_on(store.run(move |db| db.watch_state(profile, "episode", &target.media_id())));
        assert!(state.unwrap().unwrap().0 >= 5);
        assert!(
            requests.try_recv().is_err(),
            "offline playback contacted the portal worker"
        );
        fs::remove_dir_all(root).unwrap();
    }

    fn wait(mut condition: impl FnMut() -> bool) {
        let context = glib::MainContext::default();
        let deadline = Instant::now() + Duration::from_secs(8);
        while !condition() {
            assert!(
                Instant::now() < deadline,
                "GTK playback verification timed out"
            );
            while context.pending() {
                context.iteration(false);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
