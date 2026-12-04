use crate::{
    picker::string_rows,
    player::{Episode, Selection},
    Command, PortalSender,
};
use gtk::{glib, prelude::*};
use iptv_library::{Entry, Item};
use iptv_providers::stalker::SeriesEntry;
use std::{cell::RefCell, rc::Rc};
use tokio::sync::oneshot;

struct Location {
    movie: String,
    title: String,
    season: Option<(String, String)>,
}

pub struct SeriesBrowser {
    pub panel: gtk::Box,
    heading: gtk::Label,
    status: gtk::Label,
    back: gtk::Button,
    list: gtk::ListView,
    model: gtk::StringList,
    location: RefCell<Option<Location>>,
    entries: RefCell<Vec<SeriesEntry>>,
    task: RefCell<Option<glib::JoinHandle<()>>>,
    portal: PortalSender,
}

impl SeriesBrowser {
    pub fn new(portal: PortalSender, play: impl Fn(Selection) + 'static) -> Rc<Self> {
        let panel = gtk::Box::new(gtk::Orientation::Vertical, 6);
        panel.set_visible(false);
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let back = gtk::Button::with_label("Back to seasons");
        let heading = gtk::Label::builder()
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .hexpand(true)
            .xalign(0.0)
            .build();
        heading.add_css_class("heading");
        let close = gtk::Button::with_label("Close");
        header.append(&back);
        header.append(&heading);
        header.append(&close);
        panel.append(&header);

        let model = gtk::StringList::new(&[]);
        let selection = gtk::SingleSelection::new(Some(model.clone()));
        selection.set_autoselect(false);
        let list = gtk::ListView::builder()
            .model(&selection)
            .factory(&string_rows())
            .single_click_activate(true)
            .build();
        panel.append(
            &gtk::ScrolledWindow::builder()
                .child(&list)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .max_content_height(215)
                .propagate_natural_height(true)
                .build(),
        );
        let status = gtk::Label::builder().xalign(0.0).wrap(true).build();
        panel.append(&status);

        let browser = Rc::new(Self {
            panel,
            heading,
            status,
            back,
            list,
            model,
            location: RefCell::default(),
            entries: RefCell::default(),
            task: RefCell::default(),
            portal,
        });

        let weak = Rc::downgrade(&browser);
        close.connect_clicked(move |_| {
            if let Some(browser) = weak.upgrade() {
                browser.close();
            }
        });
        let weak = Rc::downgrade(&browser);
        browser.back.connect_clicked(move |_| {
            let Some(browser) = weak.upgrade() else {
                return;
            };
            if let Some(location) = browser.location.borrow_mut().as_mut() {
                location.season = None;
            }
            browser.load();
        });
        let weak = Rc::downgrade(&browser);
        browser.list.connect_activate(move |_, index| {
            let Some(browser) = weak.upgrade() else {
                return;
            };
            if let Some(episode) = browser.activate(index as usize) {
                play(episode);
            }
        });
        browser
    }

    pub fn open(self: &Rc<Self>, movie: String, title: String) {
        self.location.replace(Some(Location {
            movie,
            title,
            season: None,
        }));
        self.panel.set_visible(true);
        self.load();
    }

    pub fn close(&self) {
        self.cancel();
        self.location.take();
        self.panel.set_visible(false);
    }

    fn cancel(&self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }

    fn activate(self: &Rc<Self>, index: usize) -> Option<Selection> {
        let mut current = self.location.borrow_mut();
        let location = current.as_mut()?;
        let entries = self.entries.borrow();
        let entry = entries.get(index)?;
        if let Some((season, season_title)) = &location.season {
            let title = format!("{} · {season_title} · {}", location.title, entry.title);
            let id = serde_json::json!([location.movie, season, entry.id]).to_string();
            return Some(Selection {
                entry: Entry {
                    item: Item {
                        id,
                        kind: "episode".into(),
                        parent: Some(location.movie.clone()),
                        title,
                        raw: String::new(),
                        added: None,
                    },
                    favorite: false,
                    watched: false,
                    position: 0,
                },
                episode: Some(Episode {
                    movie: location.movie.clone(),
                    season: season.clone(),
                    id: entry.id.clone(),
                    number: entry.number.clone(),
                }),
            });
        }
        location.season = Some((entry.id.clone(), entry.title.clone()));
        drop(entries);
        // Release the location borrow before load reads it.
        drop(current);
        self.load();
        None
    }

    fn load(self: &Rc<Self>) {
        self.cancel();
        let location = self.location.borrow();
        let Some(location) = location.as_ref() else {
            return;
        };
        let title = &location.title;
        let (heading, noun) = if let Some((_, season)) = &location.season {
            (format!("{title} · {season}"), "episodes")
        } else {
            (format!("{title} · Seasons"), "seasons")
        };
        self.heading.set_text(&heading);
        self.back.set_visible(location.season.is_some());
        self.entries.borrow_mut().clear();
        self.model.splice(0, self.model.n_items(), &[]);
        self.status.set_text(&format!("Loading {noun}…"));
        self.status.set_visible(true);

        let (reply, response) = oneshot::channel();
        let season = location.season.as_ref().map(|(id, _)| id.clone());
        if self
            .portal
            .send(Command::SeriesEntries(
                location.movie.clone(),
                season,
                reply,
            ))
            .is_err()
        {
            self.status.set_text("The portal worker is unavailable.");
            return;
        }
        let weak = Rc::downgrade(self);
        self.task
            .replace(Some(glib::MainContext::default().spawn_local(async move {
                let result = response
                    .await
                    .unwrap_or_else(|_| Err("The portal worker is unavailable.".into()));
                let Some(browser) = weak.upgrade() else {
                    return;
                };
                browser.task.take();
                match result {
                    Ok(entries) if entries.is_empty() => browser
                        .status
                        .set_text(&format!("The portal returned no {noun}.")),
                    Ok(entries) => {
                        let titles: Vec<_> =
                            entries.iter().map(|entry| entry.title.as_str()).collect();
                        browser.model.splice(0, 0, &titles);
                        browser.entries.replace(entries);
                        browser.status.set_visible(false);
                        browser.list.grab_focus();
                    }
                    Err(error) => browser
                        .status
                        .set_text(&format!("Could not load {noun}: {error}")),
                }
            })));
    }
}
