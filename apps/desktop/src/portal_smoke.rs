use crate::PortalSettings;
use media_hub_core::epg;
use media_hub_providers::stalker::{catalog_id, video_id, Error, Kind, Playback, Stalker};
use serde_json::Value;
use std::{env, path::PathBuf, time::Duration};

fn required(name: &str) -> String {
    env::var(name)
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| panic!("Set {name} for the authorized portal smoke test"))
}

async fn sample(portal: &mut Stalker, kind: Kind, section: &str) -> Value {
    let category = required(&format!("MEDIA_HUB_M6_{section}_CATEGORY"));
    let id = required(&format!("MEDIA_HUB_M6_{section}_ID"));
    assert!(
        portal
            .categories(kind)
            .await
            .unwrap()
            .iter()
            .any(
                |row| media_hub_providers::stalker::field(row, &["id", "category_id"]).as_deref()
                    == Some(&category)
            ),
        "{section} category missing"
    );
    portal
        .catalog_rows(kind, &category)
        .await
        .unwrap()
        .into_iter()
        .find(|row| catalog_id(row, kind).as_deref() == Some(&id))
        .unwrap_or_else(|| panic!("{section} title missing from the catalog"))
}

async fn read_media(client: &reqwest::Client, link: &Playback) -> Result<(), &'static str> {
    let mut response = client
        .get(link.url.clone())
        .header("User-Agent", &link.media_user_agent)
        .header("Accept-Encoding", "identity")
        .header("Range", "bytes=0-65535")
        .send()
        .await
        .map_err(|_| "Media request failed")?;
    if !response.status().is_success() {
        return Err("Media host rejected the request");
    }
    if response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.to_ascii_lowercase().starts_with("text/html"))
    {
        return Err("Media host returned HTML");
    }
    match response.chunk().await {
        Ok(Some(bytes)) if !bytes.is_empty() => Ok(()),
        _ => Err("Media response contained no bytes"),
    }
}

#[tokio::test]
#[ignore = "requires explicitly selected media on an authorized private portal"]
async fn authorized_portal() {
    let path = PathBuf::from(required("MEDIA_HUB_M6_PORTAL_SETTINGS"));
    let settings = PortalSettings::load(&path)
        .expect("load settings")
        .expect("portal settings file");
    let mut portal = Stalker::new(settings.config().expect("valid portal address")).unwrap();
    portal.authenticate().await.unwrap();
    println!("Portal authenticated");
    match portal.account_info().await {
        Ok(Value::Object(_)) => println!("Account information verified"),
        Ok(Value::Bool(false) | Value::Null) => {
            println!("Portal did not expose account information")
        }
        Ok(_) => panic!("Unexpected account information response"),
        Err(error) => panic!("Account information request failed: {error}"),
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() < 5
                && matches!(attempt.url().scheme(), "http" | "https")
                && attempt.url().username().is_empty()
                && attempt.url().password().is_none()
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .unwrap();

    let channel = sample(&mut portal, Kind::Live, "LIVE").await;
    let channel_id = catalog_id(&channel, Kind::Live).unwrap();
    let epg = portal.short_epg(&channel_id).await.unwrap();
    let guide = epg::normalize(&epg).expect("valid EPG reply");
    if env::var_os("MEDIA_HUB_M6_SKIP_LIVE_MEDIA").is_none() {
        // Creating a temporary live link avoids changing the provider's last tuned channel.
        let link = portal
            .create_link(
                Kind::Live,
                channel["cmd"].as_str().expect("channel command"),
                "",
            )
            .await
            .unwrap();
        read_media(&client, &link).await.expect("live stream");
    }
    println!("Live catalog and EPG verified ({} programs)", guide.len());

    let movie = sample(&mut portal, Kind::Movie, "MOVIE").await;
    let movie_id = video_id(&movie).unwrap();
    match portal.movie_details(&movie_id).await {
        Ok(metadata) => assert!(metadata.is_object(), "expected movie metadata"),
        Err(Error::Response("movie details unavailable")) => {
            assert!(media_hub_providers::stalker::field(&movie, &["name", "title"]).is_some());
            println!(
                "Portal declined the dedicated movie details request; catalog metadata available"
            );
        }
        Err(error) => panic!("Movie details request failed: {error}"),
    }
    let link = portal
        .resolve_video_with_command(&movie_id, None, None, None, movie["cmd"].as_str())
        .await
        .unwrap();
    let media = read_media(&client, &link).await;
    portal.finish_playback(&link, None).await.unwrap();
    media.expect("movie stream");
    println!("Movie catalog, metadata, media and cleanup verified");

    let series = sample(&mut portal, Kind::Series, "SERIES").await;
    let series_id = video_id(&series).unwrap();
    let seasons = portal.series_entries(&series_id, None).await.unwrap();
    assert!(!seasons.is_empty(), "series has no seasons");
    let mut episode_count = 0;
    let mut first_episode = None;
    for season in &seasons {
        let episodes = portal
            .series_entries(&series_id, Some(&season.id))
            .await
            .unwrap();
        episode_count += episodes.len();
        if first_episode.is_none() {
            first_episode = episodes.into_iter().next().map(|episode| (season, episode));
        }
    }
    if let Ok(expected) = env::var("MEDIA_HUB_M6_EXPECT_SEASONS") {
        assert_eq!(
            seasons.len(),
            expected.parse::<usize>().expect("numeric season count")
        );
    }
    if let Ok(expected) = env::var("MEDIA_HUB_M6_EXPECT_EPISODES") {
        assert_eq!(
            episode_count,
            expected.parse::<usize>().expect("numeric episode count")
        );
    }
    let (season, episode) = first_episode.expect("series has no episodes");
    let link = portal
        .resolve_video(
            &series_id,
            Some(&season.id),
            Some(&episode.id),
            episode.number.as_deref(),
        )
        .await
        .unwrap();
    let media = read_media(&client, &link).await;
    portal.finish_playback(&link, None).await.unwrap();
    media.expect("episode stream");
    println!(
        "Series hierarchy, media and cleanup verified ({} seasons, {episode_count} episodes)",
        seasons.len()
    );

    let live = portal.favorite_ids(Kind::Live).await.unwrap();
    let vod = portal.favorite_ids(Kind::Movie).await.unwrap();
    println!(
        "Portal favorites verified ({} live, {} VOD)",
        live.len(),
        vod.len()
    );
}
