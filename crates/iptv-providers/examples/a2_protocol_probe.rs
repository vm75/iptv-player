//! Run only against the local synthetic differential fixture.
use iptv_providers::stalker::{ClientOptions, Config, Device, Kind, Stalker};
use reqwest::Url;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let mut args = std::env::args().skip(1);
    let endpoint = Url::parse(&args.next().expect("fixture URL")).unwrap();
    assert!(endpoint.host_str() == Some("127.0.0.1"));
    let mode = args.next().expect("mode");
    let mag = mode == "mag520";
    assert!(mag || mode == "generic");
    let mut portal = Stalker::new(Config {
        endpoint, mac: "02:00:00:00:00:01".into(),
        serial: if mag { "FIXTURESERIAL".into() } else { String::new() },
        device_id: if mag { "a".repeat(64) } else { String::new() },
        device_id2: if mag { "Ab".repeat(32) } else { String::new() },
        timezone: "Europe/Paris".into(), user_agent: "fixture-api".into(),
        device: if mag { Device::Mag520 {
            signature: "fixture-signature".into(), prehash: "c".repeat(40),
            hw_version_2: "d".repeat(40), adid: "fixture-adid".into(),
        } } else { Device::Generic },
        options: if mag { ClientOptions {
            hw_version: Some("fixture-hw".into()), image_version: Some("221".into()),
            portal_version: Some("5.6.11".into()), media_user_agent: None,
        } } else { ClientOptions::default() },
    }).unwrap();
    portal.authenticate().await.unwrap();
    if mag {
        portal.initialize().await.unwrap();
        portal.poll_events().await.unwrap();
    }
    let rows = portal.categories(Kind::Movie).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], "4");
}
