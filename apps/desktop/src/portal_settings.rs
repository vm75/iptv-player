use gtk::{gio, glib, prelude::*};
use media_hub_providers::stalker::{ClientOptions, Config, Device, API_USER_AGENT, MEDIA_USER_AGENT};
use serde::{Deserialize, Serialize};
use std::{
    error::Error,
    fs,
    io::{ErrorKind, Write},
    path::Path,
    process::{Command, Stdio},
};

#[derive(Deserialize, Serialize)]
struct KeyringReference {
    keyring_ref: String,
}

fn keyring_command(action: &str, key: &str) -> Command {
    let mut command = Command::new("secret-tool");
    command.arg(action);
    if action == "store" {
        command.arg("--label=IPTV Player portal settings");
    }
    command.args(["application", "org.iptvplayer.desktop", "settings-id", key]);
    command.stderr(Stdio::null());
    command
}

fn store_secret(key: &str, data: &[u8]) -> bool {
    let Ok(mut child) = keyring_command("store", key)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let written = child
        .stdin
        .take()
        .is_some_and(|mut stdin| stdin.write_all(data).is_ok());
    child.wait().is_ok_and(|status| status.success()) && written
}

fn forget_secret(key: &str) {
    let _ = keyring_command("clear", key)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status();
}

fn lookup_secret(key: &str) -> Result<Vec<u8>, &'static str> {
    let output = keyring_command("lookup", key)
        .stdin(Stdio::null())
        .output()
        .map_err(|_| "Desktop keyring unavailable")?;
    if !output.status.success() {
        return Err("Could not load portal settings from the desktop keyring");
    }
    Ok(output.stdout)
}

fn read_private_file(path: &Path) -> Result<Option<Vec<u8>>, std::io::Error> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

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
    #[serde(default)]
    timezone: Option<String>,
    #[serde(default)]
    user_agent: Option<String>,
    #[serde(default)]
    hw_version: Option<String>,
    #[serde(default)]
    image_version: Option<String>,
    #[serde(default)]
    portal_version: Option<String>,
    #[serde(default)]
    media_user_agent: Option<String>,
}

impl PortalSettings {
    pub fn load(path: &Path) -> Result<Option<Self>, Box<dyn Error>> {
        Self::load_with(path, lookup_secret)
    }

    fn load_with(
        path: &Path,
        lookup: impl FnOnce(&str) -> Result<Vec<u8>, &'static str>,
    ) -> Result<Option<Self>, Box<dyn Error>> {
        let Some(data) = read_private_file(path)? else {
            return Ok(None);
        };
        if let Ok(reference) = serde_json::from_slice::<KeyringReference>(&data) {
            if !glib::uuid_string_is_valid(&reference.keyring_ref) {
                return Err("Invalid desktop keyring reference".into());
            }
            return serde_json::from_slice(&lookup(&reference.keyring_ref)?)
                .map(Some)
                .map_err(|_| "Invalid portal settings in the desktop keyring".into());
        }
        serde_json::from_slice(&data)
            .map(Some)
            .map_err(|_| "Invalid portal settings file".into())
    }

    pub(crate) fn save(&self, path: &Path) -> Result<(), Box<dyn Error>> {
        self.save_with(path, store_secret, forget_secret)
    }

    fn save_with(
        &self,
        path: &Path,
        store: impl FnOnce(&str, &[u8]) -> bool,
        forget: impl FnOnce(&str),
    ) -> Result<(), Box<dyn Error>> {
        let data = serde_json::to_vec(self)?;
        let previous = read_private_file(path)?
            .and_then(|data| serde_json::from_slice::<KeyringReference>(&data).ok())
            .filter(|reference| glib::uuid_string_is_valid(&reference.keyring_ref));
        let key = glib::uuid_string_random().to_string();
        if store(&key, &data) {
            let reference = KeyringReference { keyring_ref: key };
            let marker = serde_json::to_vec(&reference)?;
            if let Err(error) = write_private_file(path, &marker) {
                forget(&reference.keyring_ref);
                return Err(error.into());
            }
            if let Some(previous) = previous {
                forget(&previous.keyring_ref);
            }
            return Ok(());
        }
        if previous.is_some() {
            return Err("Could not update portal settings in the desktop keyring".into());
        }
        write_private_file(path, &data)?;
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
            timezone: self
                .timezone
                .clone()
                .unwrap_or_else(|| "Europe/Paris".into()),
            user_agent: self
                .user_agent
                .clone()
                .unwrap_or_else(|| API_USER_AGENT.into()),
            device,
            options: ClientOptions {
                hw_version: self.hw_version.clone(),
                image_version: self.image_version.clone(),
                portal_version: self.portal_version.clone(),
                media_user_agent: self.media_user_agent.clone(),
            },
        })
    }
}

fn write_private_file(path: &Path, data: &[u8]) -> Result<(), glib::Error> {
    gio::File::for_path(path).replace_contents(
        data,
        None,
        false,
        gio::FileCreateFlags::PRIVATE | gio::FileCreateFlags::REPLACE_DESTINATION,
        gio::Cancellable::NONE,
    )?;
    Ok(())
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
    let timezone = field(
        11,
        "Timezone",
        "Europe/Paris",
        settings.timezone.as_deref().unwrap_or_default(),
        true,
    );
    let user_agent = field(
        12,
        "Portal user agent",
        API_USER_AGENT,
        settings.user_agent.as_deref().unwrap_or_default(),
        true,
    );
    let hw_version = field(
        13,
        "HW version",
        "1.7-BD-00",
        settings.hw_version.as_deref().unwrap_or_default(),
        true,
    );
    let image_version = field(
        14,
        "Image version",
        "220",
        settings.image_version.as_deref().unwrap_or_default(),
        true,
    );
    let portal_version = field(
        15,
        "Portal version",
        "5.6.10",
        settings.portal_version.as_deref().unwrap_or_default(),
        true,
    );
    let media_user_agent = field(
        16,
        "Media user agent",
        MEDIA_USER_AGENT,
        settings.media_user_agent.as_deref().unwrap_or_default(),
        true,
    );

    let path = path.to_owned();
    let status = status.clone();
    dialog.connect_response(move |dialog, response| {
        if response == gtk::ResponseType::Accept {
            let optional =
                |entry: &gtk::Entry| (!entry.text().is_empty()).then(|| entry.text().to_string());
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
                timezone: optional(&timezone),
                user_agent: optional(&user_agent),
                hw_version: optional(&hw_version),
                image_version: optional(&image_version),
                portal_version: optional(&portal_version),
                media_user_agent: optional(&media_user_agent),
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
        let (file, stream) = gio::File::new_tmp(Some("media-hub-portal-XXXXXX")).unwrap();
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
            ..PortalSettings::default()
        };

        settings
            .save_with(&path, |_, _| false, |_| unreachable!())
            .unwrap();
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

    #[test]
    fn keyring_migration_keeps_settings_off_disk_and_preserves_the_old_entry_on_failure() {
        use std::{cell::RefCell, collections::HashMap};

        let (file, stream) = gio::File::new_tmp(Some("media-hub-portal-XXXXXX")).unwrap();
        stream.close(gio::Cancellable::NONE).unwrap();
        let path = file.path().unwrap();
        let mut settings = PortalSettings {
            endpoint: "https://portal.invalid".into(),
            mac: "02:00:00:00:00:01".into(),
            signature: "synthetic-provisioning-signature".into(),
            profile: "Default".into(),
            ..PortalSettings::default()
        };
        let entries = RefCell::new(HashMap::<String, Vec<u8>>::new());
        let store = |key: &str, data: &[u8]| {
            entries.borrow_mut().insert(key.into(), data.into());
            true
        };
        let lookup = |key: &str| {
            entries
                .borrow()
                .get(key)
                .cloned()
                .ok_or("missing fixture item")
        };
        let forget = |key: &str| {
            entries.borrow_mut().remove(key);
        };
        settings
            .save_with(&path, |_, _| false, |_| unreachable!())
            .unwrap();
        assert!(fs::read_to_string(&path)
            .unwrap()
            .contains(&settings.signature));
        settings.save_with(&path, store, forget).unwrap();
        let first_marker = fs::read_to_string(&path).unwrap();
        assert!(!first_marker.contains(&settings.signature));
        assert_eq!(
            PortalSettings::load_with(&path, lookup)
                .unwrap()
                .unwrap()
                .mac,
            settings.mac
        );
        settings.profile = "Other".into();
        assert!(settings
            .save_with(&path, |_, _| false, |_| unreachable!())
            .is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), first_marker);
        settings.save_with(&path, store, forget).unwrap();
        assert_eq!(entries.borrow().len(), 1);
        assert_eq!(
            PortalSettings::load_with(&path, lookup)
                .unwrap()
                .unwrap()
                .profile,
            "Other"
        );
        file.delete(gio::Cancellable::NONE).unwrap();
    }
}
