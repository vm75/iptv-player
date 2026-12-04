use gtk::{gio, prelude::*};
use iptv_providers::stalker::{Config, Device};
use serde::{Deserialize, Serialize};
use std::{error::Error, fs, io::ErrorKind, path::Path};

#[derive(Default, Deserialize, Serialize)]
pub struct PortalSettings {
    endpoint: String,
    mac: String,
    serial: String,
    device_id: String,
    device_id2: String,
    signature: String,
    prehash: String,
    hw_version_2: String,
    adid: String,
    pub profile: String,
    mag520: bool,
}

impl PortalSettings {
    pub fn load(path: &Path) -> Result<Option<Self>, Box<dyn Error>> {
        match fs::read(path) {
            Ok(data) => Ok(Some(serde_json::from_slice(&data)?)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub(crate) fn save(&self, path: &Path) -> Result<(), Box<dyn Error>> {
        let data = serde_json::to_vec_pretty(self)?;
        gio::File::for_path(path).replace_contents(
            &data,
            None,
            false,
            gio::FileCreateFlags::PRIVATE | gio::FileCreateFlags::REPLACE_DESTINATION,
            gio::Cancellable::NONE,
        )?;
        Ok(())
    }

    pub fn config(&self) -> Result<Config, url::ParseError> {
        let device = if self.mag520 {
            Device::Mag520 {
                signature: self.signature.clone(),
                prehash: self.prehash.clone(),
                hw_version_2: self.hw_version_2.clone(),
                adid: self.adid.clone(),
            }
        } else {
            Device::Generic
        };
        Ok(Config {
            endpoint: url::Url::parse(self.endpoint.trim())?,
            mac: self.mac.clone(),
            serial: self.serial.clone(),
            device_id: self.device_id.clone(),
            device_id2: self.device_id2.clone(),
            timezone: "Europe/Paris".into(),
            user_agent: "Mozilla/5.0 (QtEmbedded; U; Linux; C) AppleWebKit/533.3 (KHTML, like Gecko) MAG200 stbapp ver: 2 rev: 250 Safari/533.3".into(),
            device,
        })
    }
}

pub fn show(parent: &gtk::ApplicationWindow, path: &Path, status: &gtk::Label) {
    let dialog = gtk::Dialog::builder()
        .title("Portal settings")
        .transient_for(parent)
        .modal(true)
        .destroy_with_parent(true)
        .default_width(550)
        .build();
    dialog.add_button("Cancel", gtk::ResponseType::Cancel);
    dialog.add_button("Save", gtk::ResponseType::Accept);
    dialog.set_default_response(gtk::ResponseType::Accept);

    let content = dialog.content_area();
    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(16);
    content.set_margin_end(16);
    content.set_spacing(12);
    let grid = gtk::Grid::builder()
        .column_spacing(12)
        .row_spacing(8)
        .build();
    content.append(&grid);
    let error = gtk::Label::builder().wrap(true).xalign(0.0).build();
    error.add_css_class("error");
    error.set_visible(false);
    content.append(&error);
    let settings = match PortalSettings::load(path) {
        Ok(Some(settings)) => settings,
        result => {
            if let Err(err) = result {
                error.set_text(&format!("Could not load portal settings: {err}"));
                error.set_visible(true);
            }
            PortalSettings {
                profile: "Default".into(),
                ..PortalSettings::default()
            }
        }
    };

    let field = |row, name, hint, value: &str, visible| {
        let entry = gtk::Entry::builder()
            .placeholder_text(hint)
            .text(value)
            .visibility(visible)
            .hexpand(true)
            .activates_default(true)
            .build();
        let label = gtk::Label::builder().label(name).xalign(0.0).build();
        label.set_mnemonic_widget(Some(&entry));
        grid.attach(&label, 0, row, 1, 1);
        grid.attach(&entry, 1, row, 1, 1);
        entry
    };
    let endpoint = field(
        0,
        "Portal URL",
        "https://portal.example/stalker_portal",
        &settings.endpoint,
        true,
    );
    let mac = field(1, "MAC", "Registered MAC", &settings.mac, false);
    let serial = field(2, "Serial", "Serial", &settings.serial, false);
    let device_id = field(3, "Device ID", "Device ID", &settings.device_id, false);
    let device_id2 = field(4, "Device ID 2", "Device ID 2", &settings.device_id2, false);
    let profile = field(5, "Profile", "Default", &settings.profile, true);
    let mag520 = gtk::CheckButton::with_label("MAG520 / STBEmu");
    mag520.set_active(settings.mag520);
    grid.attach(&mag520, 0, 6, 2, 1);
    let signature = field(
        7,
        "Signature",
        "MAG520 signature",
        &settings.signature,
        false,
    );
    let prehash = field(8, "Prehash", "MAG520 prehash", &settings.prehash, false);
    let hw_version_2 = field(
        9,
        "HW version 2",
        "MAG520 hardware hash",
        &settings.hw_version_2,
        false,
    );
    let adid = field(10, "ADID", "Optional ADID", &settings.adid, false);

    let path = path.to_owned();
    let status = status.clone();
    dialog.connect_response(move |dialog, response| {
        if response == gtk::ResponseType::Accept {
            let settings = PortalSettings {
                endpoint: endpoint.text().to_string(),
                mac: mac.text().to_string(),
                serial: serial.text().to_string(),
                device_id: device_id.text().to_string(),
                device_id2: device_id2.text().to_string(),
                signature: signature.text().to_string(),
                prehash: prehash.text().to_string(),
                hw_version_2: hw_version_2.text().to_string(),
                adid: adid.text().to_string(),
                profile: profile.text().to_string(),
                mag520: mag520.is_active(),
            };
            if let Err(err) = settings.save(&path) {
                error.set_text(&format!("Could not save portal settings: {err}"));
                error.set_visible(true);
                return;
            }
            status.set_text("Portal settings saved.");
        }
        dialog.destroy();
    });
    dialog.present();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn saves_and_reloads_settings_with_an_invalid_endpoint() {
        let (file, stream) = gio::File::new_tmp(Some("iptv-portal-XXXXXX")).unwrap();
        stream.close(gio::Cancellable::NONE).unwrap();
        let path = file.path().unwrap();
        let settings = PortalSettings {
            endpoint: "unfinished endpoint".into(),
            mac: "00:11:22:33:44:55".into(),
            serial: "serial".into(),
            device_id: "device-id".into(),
            device_id2: "device-id-2".into(),
            signature: "signature".into(),
            prehash: "prehash".into(),
            hw_version_2: "hardware".into(),
            adid: "adid".into(),
            profile: "Test profile".into(),
            mag520: true,
        };

        settings.save(&path).unwrap();
        let reloaded = PortalSettings::load(&path).unwrap().unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        file.delete(gio::Cancellable::NONE).unwrap();

        assert_eq!(
            serde_json::to_value(&reloaded).unwrap(),
            serde_json::to_value(&settings).unwrap()
        );
        assert!(reloaded.config().is_err());
        assert_eq!(mode & 0o777, 0o600);
    }
}
