use crate::{
    picker::string_rows,
    player::{Episode, Selection},
    Command, PortalSender, Store,
};
use gtk::{glib, prelude::*};
use media_hub_library::{Entry, Item};
use media_hub_providers::stalker::SeriesEntry;
use std::{cell::{Cell,RefCell}, rc::Rc};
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
    download_group: gtk::Button,
    list: gtk::ListView,
    model: gtk::StringList,
    location: RefCell<Option<Location>>,
    entries: RefCell<Vec<SeriesEntry>>,
    task: RefCell<Option<glib::JoinHandle<()>>>,
    continue_task: RefCell<Option<glib::JoinHandle<()>>>,
    portal: PortalSender,
    store: Store,
    profile: Cell<Option<i64>>,
    selection: gtk::SingleSelection,
    pending_selection: RefCell<Option<String>>,
}

impl SeriesBrowser {
    pub fn new(
        portal: PortalSender,
        store: Store,
        play: impl Fn(Selection) + 'static,
        download: impl Fn(Selection) + 'static,
        download_account: impl Fn() -> Result<String, String> + 'static,
    ) -> Rc<Self> {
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
        let actions = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .max_children_per_line(3)
            .column_spacing(4)
            .row_spacing(4)
            .build();
        panel.append(&actions);
        let download_group = gtk::Button::with_label("Download whole series");

        let model = gtk::StringList::new(&[]);
        let selection = gtk::SingleSelection::new(Some(model.clone()));
        selection.set_autoselect(false);
        selection.set_can_unselect(true);
        let list = gtk::ListView::builder()
            .model(&selection)
            .factory(&string_rows())
            .single_click_activate(false)
            .build();
        panel.append(
            &gtk::ScrolledWindow::builder()
                .child(&list)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vexpand(true)
                .build(),
        );
        let status = gtk::Label::builder().xalign(0.0).wrap(true).build();
        panel.append(&status);

        let browser = Rc::new(Self {
            panel,
            heading,
            status,
            back,
            download_group: download_group.clone(),
            list,
            model,
            location: RefCell::default(),
            entries: RefCell::default(),
            task: RefCell::default(),
            continue_task: RefCell::default(),
            portal,
            store,
            profile:Cell::new(None),
            selection,
            pending_selection: RefCell::default(),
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
        let play=Rc::new(play);
        let open=gtk::Button::with_label("Open / Play");
        actions.insert(&open, -1);
        {
            let weak=Rc::downgrade(&browser);
            let play=play.clone();
            open.connect_clicked(move |_| {
                if let Some(b)=weak.upgrade(){if let Some(item)=b.activate(b.selection.selected() as usize){play(item);}}
            });
        }
        let download_button = gtk::Button::with_label("Download episode");
        actions.insert(&download_button, -1);
        {
            let weak = Rc::downgrade(&browser);
            download_button.connect_clicked(move |_| {
                let Some(browser) = weak.upgrade() else { return };
                if let Some(episode) = browser.selected_episode(browser.selection.selected() as usize) {
                    download(episode);
                } else {
                    browser.status.set_text("Open a season and select an episode to download.");
                }
            });
        }
        actions.insert(&download_group, -1);
        {
            let weak = Rc::downgrade(&browser);
            download_group.connect_clicked(move |_| {
                let Some(browser) = weak.upgrade() else { return; };
                match download_account() {
                    Ok(account) => browser.download_group(account),
                    Err(error) => {
                        browser.status.set_text(&error);
                        browser.status.set_visible(true);
                    }
                }
            });
        }
        for (label,mode,watched) in [
            ("Mark selected",0,true),("Unmark selected",0,false),("Mark through",1,true),
            ("Mark series",2,true),("Unmark series",2,false)
        ] {
            let button=gtk::Button::with_label(label);
            actions.insert(&button, -1);
            let weak=Rc::downgrade(&browser);
            button.connect_clicked(move |_|{if let Some(b)=weak.upgrade(){b.mark(mode,watched);}});
        }
        let favorite=gtk::Button::with_label("Favorite episode");
        actions.insert(&favorite, -1);
        {
            let weak=Rc::downgrade(&browser);
            favorite.connect_clicked(move |_|{if let Some(b)=weak.upgrade(){b.favorite_episode();}});
        }
        let refresh=gtk::Button::with_label("Refresh progress");
        actions.insert(&refresh, -1);
        {
            let weak=Rc::downgrade(&browser);
            refresh.connect_clicked(move |_|{if let Some(b)=weak.upgrade(){b.refresh_labels();}});
        }
        let next=gtk::Button::with_label("Continue series");
        actions.insert(&next, -1);
        {
            let weak=Rc::downgrade(&browser);
            let play=play.clone();
            next.connect_clicked(move |_|{if let Some(b)=weak.upgrade(){b.continue_series(play.clone());}});
        }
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

    pub fn open(self: &Rc<Self>, profile:i64, movie: String, title: String) {
        if let Some(task)=self.continue_task.take(){task.abort();}
        self.profile.set(Some(profile));
        self.pending_selection.take();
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
        if let Some(task)=self.continue_task.take(){task.abort();}
        self.location.take();
        self.pending_selection.take();
        self.profile.set(None);
        self.panel.set_visible(false);
    }

    pub fn show_playing(self: &Rc<Self>, profile: i64, episode: &Episode) {
        let location = self.location.borrow();
        let series = location.as_ref().filter(|l| l.movie == episode.movie);
        if self.profile.get() == Some(profile) && series
            .and_then(|l| l.season.as_ref()).is_some_and(|(id, _)| *id == episode.season)
        {
            self.select_episode(&episode.id);
            if self.task.borrow().is_some() {
                self.pending_selection.replace(Some(episode.id.clone()));
            }
            return;
        }
        let title = series.map(|l| l.title.clone()).unwrap_or_default();
        drop(location);
        if let Some(task) = self.continue_task.take() {
            task.abort();
        }
        self.profile.set(Some(profile));
        self.location.replace(Some(Location {
            movie: episode.movie.clone(),
            title,
            season: Some((episode.season.clone(), "Episodes".into())),
        }));
        self.pending_selection.replace(Some(episode.id.clone()));
        self.panel.set_visible(true);
        self.load();
    }

    fn select_episode(&self, id: &str) {
        let index = self.entries.borrow().iter().position(|entry| entry.id == id);
        if let Some(index) = index {
            self.selection.set_selected(index as u32);
        }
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
        if location.season.is_some() {
            drop(entries);
            drop(current);
            return self.selected_episode(index);
        }
        location.season = Some((entry.id.clone(), entry.title.clone()));
        drop(entries);
        // Release the location borrow before load reads it.
        drop(current);
        self.load();
        None
    }

    fn selected_episode(&self, index: usize) -> Option<Selection> {
        let current = self.location.borrow();
        let location = current.as_ref()?;
        let (season, season_title) = location.season.as_ref()?;
        let entries = self.entries.borrow();
        let entry = entries.get(index)?;
        let title = if location.title.is_empty() {
            entry.title.clone()
        } else {
            format!("{} · {season_title} · {}", location.title, entry.title)
        };
        let id = serde_json::json!([location.movie, season, entry.id]).to_string();
        Some(Selection {
            entry: Entry {
                channel_number: None,
                item: Item {
                    id,
                    kind: "episode".into(),
                    parent: Some(location.movie.clone()),
                    title,
                    raw: String::new(),
                    added: None,
                },
                favorite: false,
                portal_favorite: false,
                watched: false,
                position: 0,
            },
            episode: Some(Episode {
                movie: location.movie.clone(),
                season: season.clone(),
                id: entry.id.clone(),
                number: entry.number.clone(),
            }),
        })
    }

    fn download_group(self: &Rc<Self>, account: String) {
        let (movie, title, season) = {
            let location = self.location.borrow();
            let Some(location) = location.as_ref() else { return; };
            let title = if location.title.is_empty() { "Series".into() } else { location.title.clone() };
            (location.movie.clone(), title, location.season.clone())
        };
        let profile = self.profile.get();
        let (reply, response) = oneshot::channel();
        if self.portal.send(Command::SeriesDownload {
            account, movie: movie.clone(), title, season: season.clone(), reply,
        }).is_err() {
            self.status.set_text("The portal worker is unavailable.");
            self.status.set_visible(true);
            return;
        }
        self.download_group.set_sensitive(false);
        self.status.set_text("Loading episodes to download…");
        self.status.set_visible(true);
        let weak = Rc::downgrade(self);
        glib::MainContext::default().spawn_local(async move {
            let result = response.await;
            let Some(browser) = weak.upgrade() else { return; };
            browser.download_group.set_sensitive(true);
            if browser.profile.get() != profile || !browser.location.borrow().as_ref()
                .is_some_and(|loc| loc.movie == movie && loc.season == season)
            {
                return;
            }
            let status = match result {
                Ok(Ok(0)) => "These episodes are already in Downloads.".into(),
                Ok(Ok(count)) => format!("Added {count} episodes to Downloads."),
                Ok(Err(error)) => error,
                Err(_) => "Download request canceled.".into(),
            };
            browser.status.set_text(&status);
            browser.status.set_visible(true);
        });
    }

    fn favorite_episode(self:&Rc<Self>){
        let Some(profile)=self.profile.get() else{return;};
        let id={
            let loc=self.location.borrow();
            let entries=self.entries.borrow();
            let Some(loc)=loc.as_ref() else{return;};
            let (Some((season,_)),Some(entry))=(&loc.season,entries.get(self.selection.selected() as usize)) else{return;};
            serde_json::json!([loc.movie,season,entry.id]).to_string()
        };
        let b=self.clone();
        glib::MainContext::default().spawn_local(async move{
            let result=b.store.run(move|db|db.toggle_local_favorite(profile,"episode",&id)).await;
            if b.profile.get()!=Some(profile){return;}
            if let Err(error)=result{b.status.set_text(&error);b.status.set_visible(true);}else{b.refresh_labels();}
        });
    }

    fn mark(self:&Rc<Self>,mode:i32,watched:bool){
        let Some(profile)=self.profile.get() else{return;};
        let (movie,season,through,episode)={
            let loc=self.location.borrow();
            let Some(loc)=loc.as_ref() else{return;};
            let entries=self.entries.borrow();
            let selected=entries.get(self.selection.selected() as usize);
            let (season,through,episode)=match mode{
                2=>(None,None,None),
                1=>{
                    let (Some((season,_)),Some(entry))=(&loc.season,selected) else {self.status.set_text("Select an episode first.");self.status.set_visible(true);return;};
                    (None,Some(serde_json::json!([loc.movie,season,entry.id]).to_string()),None)
                }
                _=>{
                    let Some(entry)=selected else{return;};
                    if let Some((season,_))=&loc.season{
                        (None,None,Some(serde_json::json!([loc.movie,season,entry.id]).to_string()))
                    }else{(Some(entry.id.clone()),None,None)}
                }
            };
            (loc.movie.clone(),season,through,episode)
        };
        let b=self.clone();
        glib::MainContext::default().spawn_local(async move{
            // Discover the selected scope before bulk marking, but never erase
            // cached state or mark episodes which are still unknown.
            if episode.is_none(){
                b.status.set_text("Refreshing the selected scope before marking…");
                b.status.set_visible(true);
                if let Some(season_id)=season.clone(){
                    let (reply,response)=oneshot::channel();
                    if b.portal.send(Command::SeriesEntries(profile,movie.clone(),Some(season_id),reply)).is_ok(){let _=response.await;}
                }else{
                    let (reply,response)=oneshot::channel();
                    if b.portal.send(Command::SyncSeries(profile,movie.clone(),reply)).is_ok(){let _=response.await;}
                }
            }
            let result=b.store.run(move|db|{
                if let Some(id)=episode{db.mark(profile,"episode",&id,watched)?;Ok(1)}
                else{db.mark_series(profile,&movie,season.as_deref(),through.as_deref(),watched)}
            }).await;
            if b.profile.get()!=Some(profile){return;}
            match result{
                Ok(n)=>{b.status.set_text(&format!("Updated {n} known episodes."));b.refresh_labels();}
                Err(e)=>b.status.set_text(&e),
            }
            b.status.set_visible(true);
        });
    }

    fn continue_series(self:&Rc<Self>,play:Rc<impl Fn(Selection)+'static>){
        let Some(profile)=self.profile.get() else{return;};
        let Some(movie)=self.location.borrow().as_ref().map(|l|l.movie.clone()) else{return;};
        if let Some(task)=self.continue_task.take(){task.abort();}
        self.status.set_text("Checking for the next episode…");
        self.status.set_visible(true);
        let b=self.clone();
        self.continue_task.replace(Some(glib::MainContext::default().spawn_local(async move{
            let (reply,response)=oneshot::channel();
            let refreshed=b.portal.send(Command::SyncSeries(profile,movie.clone(),reply)).is_ok() && matches!(response.await,Ok(Ok(_)));
            let id=movie.clone();
            let result=b.store.run(move|db|db.next_episode(profile,&id)).await;
            if b.profile.get()!=Some(profile)||!b.location.borrow().as_ref().is_some_and(|l|l.movie==movie){return;}
            b.continue_task.take();
            match result{
                Ok(Some(item))=>{
                    b.status.set_text(if refreshed{"Playing the next unwatched episode."}else{"Refresh failed; playing the next known cached episode."});
                    play(item.into());
                }
                Ok(None)=>b.status.set_text(if refreshed{"No unwatched episodes in the current series."}else{"No known unwatched episodes. Refresh failed."}),
                Err(e)=>b.status.set_text(&e),
            }
            b.status.set_visible(true);
            b.refresh_labels();
        })));
    }

    fn refresh_labels(self:&Rc<Self>){
        let Some(profile)=self.profile.get() else{return;};
        let Some((movie,season))=self.location.borrow().as_ref().map(|l|(l.movie.clone(),l.season.as_ref().map(|s|s.0.clone()))) else{return;};
        let b=self.clone();
        glib::MainContext::default().spawn_local(async move{
            let id=movie.clone();
            let Ok(status)=b.store.run(move|db|db.series_status(profile,&id)).await else{return;};
            if b.profile.get()!=Some(profile)||!b.location.borrow().as_ref().is_some_and(|l|l.movie==movie && l.season.as_ref().map(|s|&s.0)==season.as_ref()){return;}
            let labels:Vec<_>=b.entries.borrow().iter().map(|entry|{
                let matching:Vec<_>=status.episodes.iter().filter(|e|if let Some(s)=&season{e.episode.season==*s&&e.episode.id==entry.id}else{e.episode.season==entry.id}).collect();
                let watched=matching.iter().filter(|e|e.watched).count();
                if matching.is_empty(){entry.title.clone()}
                else if season.is_some(){format!("{}{}{}{}",if matching[0].favorite{"★ "}else{""},entry.title,if watched>0{" ✓"}else{""},if matching[0].position>0&&!matching[0].watched{format!(" · resume {}s",matching[0].position)}else{String::new()})}
                else{format!("{} · {watched}/{} watched",entry.title,matching.len())}
            }).collect();
            let refs:Vec<_>=labels.iter().map(String::as_str).collect();
            let selected=b.selection.selected();
            b.model.splice(0,b.model.n_items(),&refs);
            b.selection.set_selected(selected);
            let count=status.episodes.iter().filter(|e|e.watched).count();
            b.status.set_text(&format!("{count}/{} known episodes watched · {}",status.episodes.len(),if status.caught_up(){"Caught up"}else if status.complete{"Not caught up"}else{"Incomplete hierarchy"}));
            b.status.set_visible(true);
        });
    }

    fn load(self: &Rc<Self>) {
        let Some(profile) = self.profile.get() else { return; };
        self.cancel();
        let location = self.location.borrow();
        let Some(location) = location.as_ref() else {
            return;
        };
        let title = &location.title;
        let (section, noun) = if let Some((_, season)) = &location.season {
            (season.as_str(), "episodes")
        } else {
            self.pending_selection.take();
            ("Seasons", "seasons")
        };
        let heading = if title.is_empty() { section.to_owned() } else { format!("{title} · {section}") };
        self.heading.set_text(&heading);
        self.back.set_visible(location.season.is_some());
        self.download_group.set_label(if location.season.is_some() {
            "Download season"
        } else {
            "Download whole series"
        });
        self.entries.borrow_mut().clear();
        self.model.splice(0, self.model.n_items(), &[]);
        self.status.set_text(&format!("Loading {noun}…"));
        self.status.set_visible(true);

        let (reply, response) = oneshot::channel();
        let season = location.season.as_ref().map(|(id, _)| id.clone());
        if self
            .portal
            .send(Command::SeriesEntries(
                profile,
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
                let pending_selection = browser.pending_selection.take();
                match result {
                    Ok(entries) if entries.is_empty() => browser
                        .status
                        .set_text(&format!("The portal returned no {noun}.")),
                    Ok(entries) => {
                        let titles: Vec<_> =
                            entries.iter().map(|entry| entry.title.as_str()).collect();
                        browser.model.splice(0, 0, &titles);
                        browser.entries.replace(entries);
                        if let Some(id) = pending_selection {
                            browser.select_episode(&id);
                        }
                        browser.status.set_visible(false);
                        browser.list.grab_focus();
                        browser.refresh_labels();
                    }
                    Err(error) => browser
                        .status
                        .set_text(&format!("Could not load {noun}: {error}")),
                }
            })));
    }
}
