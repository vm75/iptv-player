use crate::{
    diagnostics, kind_name,
    picker::{string_rows, Picker},
    store::Store,
    Command, PortalSender,
};
use gtk::{glib, prelude::*};
use media_hub_library::{Category, Entry, Sort};
use media_hub_providers::stalker::Kind;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Instant,
};
use tokio::sync::oneshot;

const TITLE_LIMIT: u32 = 10_000;

#[derive(Clone)]
struct Scope {
    account: String,
    profile: i64,
    endpoint: String,
    online: bool,
}

#[derive(Clone, PartialEq)]
enum Selection {
    None,
    Everything,
    Category(String),
}

pub struct Catalog {
    pub toolbar: gtk::Box,
    pub scroller: gtk::ScrolledWindow,
    pub activity: gtk::Label,
    pub count: gtk::Label,
    kinds: gtk::SingleSelection,
    menu: gtk::SingleSelection,
    category_names: gtk::StringList,
    choices: RefCell<Vec<Selection>>,
    manage: gtk::Button,
    filter: gtk::SearchEntry,
    global: gtk::SearchEntry,
    sort: gtk::SingleSelection,
    model: gtk::StringList,
    list: gtk::ListView,
    rows: gtk::SingleSelection,
    entries: RefCell<Vec<Entry>>,
    categories: RefCell<Vec<Category>>,
    scope: RefCell<Option<Scope>>,
    updating_menu: Cell<bool>,
    saving_visibility: Cell<bool>,
    category_task: RefCell<Option<glib::JoinHandle<()>>>,
    item_task: RefCell<Option<glib::JoinHandle<()>>>,
    query_task: RefCell<Option<glib::JoinHandle<()>>>,
    store: Store,
    portal: PortalSender,
}

impl Catalog {
    pub fn new(window: &gtk::ApplicationWindow, store: Store, portal: PortalSender) -> Rc<Self> {
        let kinds = Picker::new(
            "Section",
            &gtk::StringList::new(&["Live TV", "Movies", "Series"]),
            false,
        );
        let category_names = gtk::StringList::new(&["Select a category"]);
        let menu = Picker::new("Category", &category_names, true);
        let manage = gtk::Button::with_label("Manage categories…");
        manage.set_sensitive(false);
        let filter = gtk::SearchEntry::builder()
            .placeholder_text("Quick filter")
            .hexpand(true)
            .build();
        let global = gtk::SearchEntry::builder().placeholder_text("Global search (cached)").hexpand(true).build();
        let sort = Picker::new(
            "Sort titles",
            &gtk::StringList::new(&["Name A–Z", "Name Z–A", "Recently added", "Recently watched", "Provider order"]),
            false,
        );
        let refresh = gtk::Button::with_label("Refresh catalog");
        let toolbar = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let controls = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        controls.append(&kinds.button);
        controls.append(&menu.button);
        controls.append(&manage);
        controls.append(&filter);
        controls.append(&global);
        controls.append(&sort.button);
        controls.append(&refresh);
        toolbar.append(&controls);
        Picker::install_panels(&toolbar, [&kinds, &menu, &sort]);

        let model = gtk::StringList::new(&[]);
        let rows = gtk::SingleSelection::new(Some(model.clone()));
        rows.set_autoselect(false);
        rows.set_can_unselect(true);
        let list = gtk::ListView::new(Some(rows.clone()), Some(string_rows()));
        let scroller = gtk::ScrolledWindow::builder()
            .child(&list)
            .vexpand(true)
            .build();
        let activity = gtk::Label::builder().xalign(0.0).wrap(true).build();
        let count = gtk::Label::builder().xalign(0.0).build();
        let catalog = Rc::new(Self {
            toolbar,
            scroller,
            activity,
            count,
            kinds: kinds.selection,
            menu: menu.selection,
            category_names,
            choices: RefCell::new(vec![Selection::None]),
            manage,
            filter,
            global,
            sort: sort.selection,
            model,
            list,
            rows,
            entries: RefCell::default(),
            categories: RefCell::default(),
            scope: RefCell::default(),
            updating_menu: Cell::default(),
            saving_visibility: Cell::default(),
            category_task: RefCell::default(),
            item_task: RefCell::default(),
            query_task: RefCell::default(),
            store,
            portal,
        });
        let weak = Rc::downgrade(&catalog);
        catalog.kinds.connect_selected_notify(move |_| {
            if let Some(catalog) = weak.upgrade() {
                diagnostics::log(format_args!(
                    "section selected: {}",
                    kind_name(catalog.kind())
                ));
                catalog.load_categories(true);
            }
        });
        let weak = Rc::downgrade(&catalog);
        catalog.menu.connect_selected_notify(move |_| {
            if let Some(catalog) = weak.upgrade() {
                if !catalog.updating_menu.get() {
                    diagnostics::log(format_args!(
                        "category picker selected index={}",
                        catalog.menu.selected()
                    ));
                    catalog.category_changed();
                }
            }
        });
        let weak = Rc::downgrade(&catalog);
        catalog.filter.connect_search_changed(move |_| {
            if let Some(catalog) = weak.upgrade() {
                catalog.refresh_rows();
            }
        });
        let weak = Rc::downgrade(&catalog);
        catalog.global.connect_search_changed(move |_| {
            if let Some(catalog)=weak.upgrade() { catalog.refresh_rows(); }
        });
        let weak = Rc::downgrade(&catalog);
        catalog.sort.connect_selected_notify(move |_| {
            if let Some(catalog) = weak.upgrade() {
                if let Some(profile)=catalog.profile(){
                    let index=catalog.sort.selected().to_string();
                    let _=catalog.store.post(move|db|{let _=db.set_preference(profile,"catalog_sort",&index);});
                }
                catalog.refresh_rows();
            }
        });
        let weak = Rc::downgrade(&catalog);
        refresh.connect_clicked(move |_| {
            if let Some(catalog) = weak.upgrade() {
                if let Selection::Category(id) = catalog.selection() {
                    catalog.load_items(id, true);
                } else if catalog.selection() == Selection::Everything {
                    catalog.sync_everything(true);
                } else {
                    catalog.load_categories(false);
                }
            }
        });
        let weak = Rc::downgrade(&catalog);
        let window = window.downgrade();
        catalog.manage.connect_clicked(move |_| {
            diagnostics::log(format_args!("Manage categories clicked"));
            if let (Some(catalog), Some(window)) = (weak.upgrade(), window.upgrade()) {
                catalog.manage_categories(&window);
            }
        });
        catalog
    }

    pub fn set_scope(self: &Rc<Self>, account: String, profile: i64, endpoint: String, online: bool) {
        self.cancel_loads();
        let reset = self.scope.borrow().as_ref()
            .is_none_or(|scope| scope.account != account || scope.profile != profile);
        self.scope.replace(Some(Scope { account, profile, endpoint, online }));
        self.load_categories(reset);
        let catalog=self.clone();
        glib::MainContext::default().spawn_local(async move{
            let saved=catalog.store.run(move|db|db.preference(profile,"catalog_sort")).await.ok().flatten().and_then(|s|s.parse::<u32>().ok()).filter(|n|*n<5).unwrap_or(0);
            if catalog.profile()==Some(profile){catalog.sort.set_selected(saved);}
        });
    }

    pub fn profile(&self) -> Option<i64> {
        self.scope.borrow().as_ref().map(|scope| scope.profile)
    }

    pub fn account(&self) -> Option<String> {
        self.scope.borrow().as_ref().map(|s|s.account.clone())
    }

    pub fn endpoint(&self) -> Option<String> {
        self.scope.borrow().as_ref().map(|scope| scope.endpoint.clone())
    }

    pub fn switch_profile(self: &Rc<Self>, profile: i64) {
        let scope = self.scope.borrow().clone();
        if let Some(scope) = scope {
            self.set_scope(scope.account, profile, scope.endpoint, scope.online);
        }
    }

    pub fn connect_selection_changed(&self, callback: impl Fn() + 'static) {
        self.rows.connect_selected_notify(move |_| callback());
    }

    pub fn connect_activate(&self, callback: impl Fn() + 'static) {
        let rows = self.rows.clone();
        self.list.connect_activate(move |_, index| {
            rows.set_selected(index);
            callback();
        });
    }

    pub fn select_channel(&self, id: &str) {
        let index = self.entries.borrow().iter()
            .position(|entry| entry.item.kind == "live" && entry.item.id == id);
        if let Some(index) = index {
            self.rows.set_selected(index as u32);
        }
    }

    pub fn selected_entry(&self) -> Option<Entry> {
        self.entries
            .borrow()
            .get(self.rows.selected() as usize)
            .cloned()
    }

    pub fn cancel_loads(&self) {
        cancel(&self.category_task);
        cancel(&self.item_task);
        cancel(&self.query_task);
        self.activity.set_text("");
        self.update_manage_button();
    }

    fn kind(&self) -> Kind {
        match self.kinds.selected() {
            0 => Kind::Live,
            1 => Kind::Movie,
            _ => Kind::Series,
        }
    }

    fn selection(&self) -> Selection {
        self.choices
            .borrow()
            .get(self.menu.selected() as usize)
            .cloned()
            .unwrap_or(Selection::None)
    }

    fn update_menu(&self, keep_selection: bool) {
        let selected = if keep_selection {
            self.selection()
        } else {
            Selection::None
        };
        let mut names = vec!["Select a category"];
        let mut choices = vec![Selection::None];
        let categories = self.categories.borrow();
        if categories.iter().any(|category| !category.hidden) {
            names.push("Everything");
            choices.push(Selection::Everything);
        }
        for category in categories.iter().filter(|category| !category.hidden) {
            names.push(&category.name);
            choices.push(Selection::Category(category.id.clone()));
        }
        let index = choices
            .iter()
            .position(|choice| *choice == selected)
            .unwrap_or(0);
        self.choices.replace(choices);
        self.updating_menu.set(true);
        self.category_names
            .splice(0, self.category_names.n_items(), &names);
        self.menu.set_selected(index as u32);
        self.updating_menu.set(false);
        diagnostics::log(format_args!(
            "{} picker rebuilt: {} categories, {} visible",
            kind_name(self.kind()),
            categories.len(),
            categories
                .iter()
                .filter(|category| !category.hidden)
                .count()
        ));
        drop(categories);
        self.update_manage_button();
    }

    fn update_manage_button(&self) {
        self.manage
            .set_sensitive(!self.saving_visibility.get() && !self.categories.borrow().is_empty());
    }

    fn load_categories(self: &Rc<Self>, reset: bool) {
        self.cancel_loads();
        if reset {
            self.categories.borrow_mut().clear();
            self.update_menu(false);
            self.clear_rows();
        }
        let Some(scope) = self.scope.borrow().clone() else {
            self.activity.set_text("Connect to load categories.");
            return;
        };
        let kind = self.kind();
        self.manage.set_sensitive(false);
        self.activity.set_text("Loading categories…");
        let catalog = self.clone();
        let task = glib::MainContext::default().spawn_local(async move {
            let profile = scope.profile;
            if let Ok(categories) = catalog.store.run(move |db| db.cached_categories(profile, kind_name(kind))).await {
                if !categories.is_empty() {
                    catalog.categories.replace(categories);
                    catalog.update_menu(true);
                    catalog.refresh_rows();
                }
            }
            if !scope.online {
                catalog.activity.set_text(if catalog.categories.borrow().is_empty() {
                    "Connect to load categories."
                } else {
                    "Showing cached categories."
                });
                return;
            }
            let result = async {
                let (reply, result) = oneshot::channel();
                catalog
                    .portal
                    .send(Command::Categories(scope.account.clone(), kind, reply))
                    .map_err(|_| "Portal worker is unavailable")?;
                let names = result.await.map_err(|_| "Portal worker is unavailable")??;
                catalog
                    .store
                    .run(move |db| {
                        db.register_categories(
                            &scope.account,
                            scope.profile,
                            kind_name(kind),
                            names,
                        )
                    })
                    .await
            }
            .await;
            match result {
                Ok(categories) => {
                    catalog.categories.replace(categories);
                    catalog.update_menu(true);
                    let categories = catalog.categories.borrow();
                    catalog.activity.set_text(if categories.is_empty() {
                        "No categories returned."
                    } else if categories.iter().all(|category| category.hidden) {
                        "All categories are hidden."
                    } else if catalog.selection() == Selection::None {
                        "Select a category to load its titles."
                    } else {
                        ""
                    });
                    drop(categories);
                    catalog.refresh_rows();
                    match catalog.selection() {
                        Selection::Category(id) => catalog.load_items(id, false),
                        Selection::Everything => catalog.sync_everything(false),
                        Selection::None => {}
                    }
                }
                Err(error) => {
                    catalog.update_manage_button();
                    catalog
                        .activity
                        .set_text(&format!("Could not load categories: {error}"));
                }
            }
        });
        self.category_task.replace(Some(task));
    }

    fn category_changed(self: &Rc<Self>) {
        cancel(&self.item_task);
        self.clear_rows();
        self.activity.set_text("");
        self.refresh_rows();
        if let Selection::Category(id) = self.selection() {
            self.load_items(id, false);
        } else if self.selection() == Selection::Everything {
            self.sync_everything(false);
        }
    }

    fn load_items(self: &Rc<Self>, id: String, force: bool) {
        let Some(scope) = self.scope.borrow().clone() else {
            return;
        };
        if !scope.online {
            self.activity.set_text("Showing cached titles.");
            self.refresh_rows();
            return;
        }
        cancel(&self.item_task);
        let kind = self.kind();
        let catalog = self.clone();
        let task = glib::MainContext::default().spawn_local(async move {
            let result = async {
                if !force {
                    let account = scope.account.clone();
                    let category = id.clone();
                    if catalog
                        .store
                        .run(move |db| db.category_synced(&account, kind_name(kind), &category))
                        .await?
                    {
                        return Ok(());
                    }
                }
                catalog.activity.set_text("Loading category titles…");
                let (reply, result) = oneshot::channel();
                catalog
                    .portal
                    .send(Command::CategoryItems {
                        account: scope.account.clone(),
                        kind,
                        id: id.clone(),
                        refresh_live: force && kind == Kind::Live,
                        reply,
                    })
                    .map_err(|_| "Portal worker is unavailable")?;
                let items = result.await.map_err(|_| "Portal worker is unavailable")??;
                catalog
                    .store
                    .run(move |db| {
                        db.merge_category(&scope.account, kind_name(kind), &id, &items, true)
                    })
                    .await
            }
            .await;
            match result {
                Ok(()) => {
                    catalog.activity.set_text("");
                    catalog.refresh_rows();
                }
                Err(error) => catalog
                    .activity
                    .set_text(&format!("Could not load category titles: {error}")),
            }
        });
        self.item_task.replace(Some(task));
    }

    fn sync_everything(self: &Rc<Self>, force: bool) {
        let Some(scope)=self.scope.borrow().clone() else {return;};
        if !scope.online {
            self.activity.set_text("Showing cached titles.");
            self.refresh_rows();
            return;
        }
        cancel(&self.item_task);
        let catalog=self.clone();
        let kind=self.kind();
        let task=glib::MainContext::default().spawn_local(async move {
            let result=media_hub_core::sync_catalog(&catalog.store,&catalog.portal,&scope.account,scope.profile,kind,force,|progress| {
                catalog.activity.set_text(&format!("Catalog: {}/{} categories processed; {} failures",progress.processed,progress.total,progress.failed));
                catalog.refresh_rows();
            }).await;
            match result {
                Ok(report)=>catalog.activity.set_text(&format!("Catalog coverage: {}/{} categories; {} refresh failures",report.complete,report.total,report.failed)),
                Err(error)=>catalog.activity.set_text(&format!("Synchronization interrupted: {error}")),
            }
            catalog.refresh_rows();
        });
        self.item_task.replace(Some(task));
    }

    fn clear_rows(&self) {
        cancel(&self.query_task);
        self.entries.borrow_mut().clear();
        self.model.splice(0, self.model.n_items(), &[]);
        self.count.set_text("");
    }

    pub fn refresh_rows(self: &Rc<Self>) {
        cancel(&self.query_task);
        let Some(profile) = self.profile() else {
            return;
        };
        let global = self.global.text().to_string();
        let category = match self.selection() {
            Selection::None if global.is_empty() => return self.clear_rows(),
            Selection::None => None,
            Selection::Everything => None,
            Selection::Category(id) => Some(id),
        };
        let kind = kind_name(self.kind());
        let filter = self.filter.text().to_string();
        let sort = match self.sort.selected() {
            1 => Sort::NameDescending,
            2 => Sort::Added,
            3 => Sort::Watched,
            4 => Sort::Provider,
            _ => Sort::Name,
        };
        let catalog = self.clone();
        let task = glib::MainContext::default().spawn_local(async move {
            match catalog
                .store
                .run(move |db| {
                    if !global.is_empty() { return db.search(profile,&global,TITLE_LIMIT+1,0); }
                    db.query(
                        profile,
                        kind,
                        category.as_deref(),
                        &filter,
                        sort,
                        TITLE_LIMIT + 1,
                        0,
                    )
                })
                .await
            {
                Ok(mut entries) => {
                    let truncated = entries.len() > TITLE_LIMIT as usize;
                    entries.truncate(TITLE_LIMIT as usize);
                    let labels = entries
                        .iter()
                        .map(|entry| {
                            format!(
                                "{}{}{}",
                                if entry.favorite { "★ " } else { "" },
                                entry.item.title,
                                if entry.watched { " ✓" } else { "" },
                            )
                        })
                        .collect::<Vec<_>>();
                    let labels = labels.iter().map(String::as_str).collect::<Vec<_>>();
                    catalog.count.set_text(&if truncated {
                        format!("Showing the first {TITLE_LIMIT} titles")
                    } else {
                        format!("{} titles", entries.len())
                    });
                    catalog.rows.set_selected(gtk::INVALID_LIST_POSITION);
                    catalog.model.splice(0, catalog.model.n_items(), &labels);
                    catalog.entries.replace(entries);
                }
                Err(error) => catalog.count.set_text(&format!("Catalog error: {error}")),
            }
        });
        self.query_task.replace(Some(task));
    }

    fn manage_categories(self: &Rc<Self>, window: &gtk::ApplicationWindow) {
        let Some(profile) = self.profile() else {
            return;
        };
        let kind = self.kind();
        let section = match kind {
            Kind::Live => "Live TV",
            Kind::Movie => "Movies",
            Kind::Series => "Series",
        };
        let dialog = gtk::Dialog::builder()
            .title(format!("Manage {section} categories"))
            .transient_for(window)
            .modal(true)
            .destroy_with_parent(true)
            .default_width(440)
            .default_height(470)
            .build();
        dialog.set_application(window.application().as_ref());
        diagnostics::window_input("category dialog", &dialog);
        dialog.add_button("Cancel", gtk::ResponseType::Cancel);
        dialog.add_button("Save", gtk::ResponseType::Accept);
        let content = dialog.content_area();
        content.set_margin_top(12);
        content.set_margin_bottom(12);
        content.set_margin_start(12);
        content.set_margin_end(12);
        content.set_spacing(8);
        content.append(
            &gtk::Label::builder()
                .label("Uncheck categories to hide them.")
                .xalign(0.0)
                .build(),
        );
        let list = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let scroller = gtk::ScrolledWindow::builder()
            .child(&list)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        content.append(&scroller);
        let error = gtk::Label::builder().xalign(0.0).wrap(true).build();
        error.add_css_class("error");
        error.set_visible(false);
        content.append(&error);
        let checks = self
            .categories
            .borrow()
            .iter()
            .map(|category| {
                let check = gtk::CheckButton::with_label(&category.name);
                check.set_active(!category.hidden);
                list.append(&check);
                (category.id.clone(), category.hidden, check)
            })
            .collect::<Vec<_>>();
        let catalog = self.clone();
        dialog.connect_response(move |dialog, response| {
            if response != gtk::ResponseType::Accept {
                diagnostics::log(format_args!("category dialog dismissed"));
                dialog.destroy();
                return;
            }
            let changes = checks
                .iter()
                .filter_map(|(id, hidden, check)| {
                    let new_hidden = !check.is_active();
                    (new_hidden != *hidden).then(|| (id.clone(), new_hidden))
                })
                .collect::<Vec<_>>();
            if changes.is_empty() {
                diagnostics::log(format_args!("category dialog saved with no changes"));
                dialog.destroy();
                return;
            }
            // Release the modal input grab before waiting for the library worker.
            dialog.set_modal(false);
            dialog.set_visible(false);
            catalog.saving_visibility.set(true);
            catalog.update_manage_button();
            catalog.activity.set_text("Saving category visibility…");
            let started = Instant::now();
            diagnostics::log(format_args!(
                "{} visibility save queued: {} changes",
                kind_name(kind),
                changes.len()
            ));
            let dialog = dialog.clone();
            let catalog = catalog.clone();
            let error = error.clone();
            glib::MainContext::default().spawn_local(async move {
                let changed = changes.iter().cloned().collect::<HashMap<_, _>>();
                let result = catalog
                    .store
                    .run(move |db| db.set_exclusions(profile, kind_name(kind), &changes))
                    .await;
                diagnostics::log(format_args!(
                    "{} visibility save {} in {:.1} ms",
                    kind_name(kind),
                    if result.is_ok() {
                        "completed"
                    } else {
                        "failed"
                    },
                    started.elapsed().as_secs_f64() * 1000.0
                ));
                catalog.saving_visibility.set(false);
                catalog.update_manage_button();
                if catalog.activity.text() == "Saving category visibility…" {
                    catalog.activity.set_text("");
                }
                let same_section = catalog.profile() == Some(profile) && catalog.kind() == kind;
                match result {
                    Ok(()) => {
                        dialog.destroy();
                        if same_section {
                            let selected = catalog.selection();
                            for category in catalog.categories.borrow_mut().iter_mut() {
                                if let Some(hidden) = changed.get(&category.id) {
                                    category.hidden = *hidden;
                                }
                            }
                            catalog.update_menu(true);
                            if catalog.selection() != selected {
                                catalog.category_changed();
                            } else {
                                catalog.refresh_rows();
                            }
                        }
                    }
                    Err(err) => {
                        let message = format!("Could not save category visibility: {err}");
                        if same_section
                            && dialog
                                .transient_for()
                                .is_some_and(|parent| parent.is_visible())
                        {
                            error.set_text(&message);
                            error.set_visible(true);
                            dialog.set_modal(true);
                            dialog.present();
                        } else {
                            dialog.destroy();
                            catalog.activity.set_text(&message);
                        }
                    }
                }
            });
        });
        diagnostics::log(format_args!(
            "{} category dialog presenting",
            kind_name(kind)
        ));
        dialog.present();
    }
}

fn cancel(task: &RefCell<Option<glib::JoinHandle<()>>>) {
    if let Some(task) = task.take() {
        task.abort();
    }
}
