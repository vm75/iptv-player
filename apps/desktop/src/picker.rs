use crate::diagnostics;
use gtk::{gdk, glib, prelude::*};

pub struct Picker {
    pub button: gtk::ToggleButton,
    pub selection: gtk::SingleSelection,
    panel: gtk::Frame,
    focus: gtk::Widget,
}

impl Picker {
    pub fn new(name: &'static str, choices: &gtk::StringList, searchable: bool) -> Self {
        let selection = gtk::SingleSelection::new(Some(choices.clone()));
        let label = gtk::Label::builder()
            .label(choices.string(0).unwrap_or_default())
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(32)
            .build();
        let button_contents = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        button_contents.append(&label);
        button_contents.append(&gtk::Image::from_icon_name("pan-down-symbolic"));
        let button = gtk::ToggleButton::builder().child(&button_contents).build();
        button.update_property(&[gtk::accessible::Property::Description(name)]);
        button.update_state(&[gtk::accessible::State::Expanded(Some(false))]);
        selection.connect_selected_item_notify(move |selection| {
            if let Some(item) = selection
                .selected_item()
                .and_downcast::<gtk::StringObject>()
            {
                label.set_text(&item.string());
            }
        });

        let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let search = searchable.then(|| {
            let filter = gtk::StringFilter::new(Some(gtk::PropertyExpression::new(
                gtk::StringObject::static_type(),
                None::<gtk::Expression>,
                "string",
            )));
            let entry = gtk::SearchEntry::builder()
                .placeholder_text("Search categories")
                .margin_top(6)
                .margin_start(6)
                .margin_end(6)
                .build();
            entry.connect_search_changed({
                let filter = filter.clone();
                move |entry| filter.set_search(Some(&entry.text()))
            });
            content.append(&entry);
            (entry, filter)
        });
        let visible = gtk::FilterListModel::new(
            Some(choices.clone()),
            search.as_ref().map(|(_, filter)| filter.clone()),
        );
        let rows = gtk::SingleSelection::new(Some(visible.clone()));
        rows.set_autoselect(false);
        let list = gtk::ListView::builder()
            .model(&rows)
            .factory(&string_rows())
            .single_click_activate(true)
            .build();
        let scroller = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .min_content_height(64)
            .max_content_height(210)
            .propagate_natural_height(true)
            .build();
        content.append(&scroller);
        // Keep choices in the main surface so the compositor does not have to stack a popup.
        let panel = gtk::Frame::builder().child(&content).visible(false).build();
        let focus = search.map_or_else(|| list.clone().upcast(), |(entry, _)| entry.upcast());

        let source = choices.clone();
        let selected = selection.clone();
        let toggle = button.downgrade();
        list.connect_activate(move |_, position| {
            let Some(item) = visible.item(position) else {
                return;
            };
            // Two different categories can have the same display name.
            let index =
                (0..source.n_items()).find(|&index| source.item(index).as_ref() == Some(&item));
            if let (Some(index), Some(toggle)) = (index, toggle.upgrade()) {
                toggle.set_active(false);
                toggle.grab_focus();
                selected.set_selected(index);
            }
        });
        panel.connect_map(move |_| diagnostics::log(format_args!("{name} picker: mapped")));
        panel.connect_unmap(move |_| diagnostics::log(format_args!("{name} picker: unmapped")));
        Self {
            button,
            selection,
            panel,
            focus,
        }
    }

    pub fn install_panels<const N: usize>(container: &gtk::Box, pickers: [&Self; N]) {
        let toggles = pickers.map(|picker| picker.button.downgrade());
        for picker in pickers {
            container.append(&picker.panel);
            let panel = picker.panel.clone();
            let focus = picker.focus.clone();
            let toggles = toggles.clone();
            picker.button.connect_toggled(move |active| {
                let open = active.is_active();
                if open {
                    for other in toggles.iter().filter_map(glib::WeakRef::upgrade) {
                        if other != *active {
                            other.set_active(false);
                        }
                    }
                }
                panel.set_visible(open);
                active.update_state(&[gtk::accessible::State::Expanded(Some(open))]);
                if open {
                    focus.grab_focus();
                }
            });
        }
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                if let Some(active) = toggles
                    .iter()
                    .filter_map(glib::WeakRef::upgrade)
                    .find(|button| button.is_active())
                {
                    active.set_active(false);
                    active.grab_focus();
                    return glib::Propagation::Stop;
                }
            }
            glib::Propagation::Proceed
        });
        container.add_controller(keys);
    }
}

pub fn string_rows() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let label = gtk::Label::builder()
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        item.set_child(Some(&label));
    });
    factory.connect_bind(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let label = item.child().and_downcast::<gtk::Label>().unwrap();
        let value = item.item().and_downcast::<gtk::StringObject>().unwrap();
        label.set_text(&value.string());
    });
    factory
}
