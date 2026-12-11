//! Scoped adapters for the existing catalog, metadata and personalization services.
use crate::{api::{self, Error, Result}, state::{Grant, Shared}};
use axum::{extract::{Query, State}, http::HeaderMap, Json};
use media_hub_core::{Command, kind_name};
use media_hub_library::Entry;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::oneshot;
use std::{collections::HashMap, sync::Mutex, time::{Duration, Instant}};

pub async fn visible(app: &Shared, grant: &Grant, kind: &str, id: &str) -> Result<Entry> {
    if !api::identifier(id) { return Err(Error::invalid()); }
    let locked=grant.adult_session.is_none();
    let (profile, kind, id) = (grant.profile, kind.to_owned(), id.to_owned());
    app.reads.run(move |db| db.with_parental_lock(locked,|db|db.entry(profile, &kind, &id)))
        .await.map_err(|_| Error::internal())?.ok_or_else(Error::missing)
}

pub fn series_id(row: &Entry) -> String {
    serde_json::from_str::<Value>(&row.item.raw).ok()
        .and_then(|v| media_hub_providers::stalker::video_id(&v))
        .unwrap_or_else(|| row.item.id.clone())
}

#[derive(Deserialize)]
pub struct ItemQuery { kind: String, id: String }

pub async fn details(State(app): State<Shared>, headers: HeaderMap, Query(q): Query<ItemQuery>) -> Result<Json<Value>> {
    let grant = api::auth(&app, &headers).await?;
    let row = visible(&app, &grant, kind_name(api::kind(&q.kind)?), &q.id).await?;
    let portal = app.portal(&grant);
    let (account, kind, id) = (portal.key.clone(), row.item.kind.clone(), row.item.id.clone());
    let cached = app.reads.run(move |db| db.fresh_metadata(&account, &kind, &id))
        .await.map_err(|_| Error::internal())?;
    let artwork_base = portal.artwork_base();
    if let Some(raw) = cached {
        if let Ok(data) = serde_json::from_str::<Value>(&raw) {
            let artwork = api::entry_artwork(&raw, &artwork_base)
                .or_else(|| api::entry_artwork(&row.item.raw, &artwork_base));
            return Ok(Json(json!({"details": media_hub_core::format_details(&data), "artwork": artwork})));
        }
    }
    tokio::spawn(async move {
        let kind = row.item.kind.clone();
        let id = row.item.id.clone();
        let catalog_artwork = api::entry_artwork(&row.item.raw, &artwork_base);
        let mut connection = portal.try_lock().ok_or_else(Error::busy)?;
        // Existing worker can serve cached metadata even after connection failure.
        let _ = portal.connect(&mut connection, grant.profile).await;
        let (reply, done) = oneshot::channel();
        portal.commands.send(Command::DetailsReply(grant.profile, row, reply)).map_err(|_| Error::portal())?;
        let text = done.await.map_err(|_| Error::portal())?.map_err(|_| Error::portal())?;
        drop(connection);
        let account = portal.key.clone();
        let cached = app.store.run(move |db| db.cached_metadata(&account, &kind, &id))
            .await.map_err(|_| Error::internal())?;
        let artwork = cached.and_then(|raw| api::entry_artwork(&raw, &artwork_base)).or(catalog_artwork);
        Ok(Json(json!({"details":text, "artwork":artwork})))
    }).await.map_err(|_| Error::internal())?
}

#[derive(Deserialize)]
pub struct EpgQuery { id: String, #[serde(default)] force: bool }

pub async fn epg(State(app): State<Shared>, headers: HeaderMap, Query(q): Query<EpgQuery>) -> Result<Json<Value>> {
    let grant = api::auth(&app, &headers).await?;
    visible(&app, &grant, "live", &q.id).await?;
    let portal = app.portal(&grant);
    if !q.force {
        let (account, channel) = (portal.key.clone(), q.id.clone());
        let cached = app.reads.run(move |db| db.guide(&account, &channel))
            .await.map_err(|_| Error::internal())?;
        if let Some(g) = cached.filter(|g| g.is_fresh(media_hub_core::epg::unix_now())) {
            return Ok(Json(guide_json(g)));
        }
    }
    let app_for_task = app.clone();
    tokio::spawn(async move {
        let mut connection = tokio::time::timeout(std::time::Duration::from_secs(8), portal.lock())
            .await.map_err(|_| Error::busy())?;
        if !q.force {
            let (account, channel) = (portal.key.clone(), q.id.clone());
            let cached = app_for_task.reads.run(move |db| db.guide(&account, &channel))
                .await.map_err(|_| Error::internal())?;
            if let Some(g) = cached.filter(|g| g.is_fresh(media_hub_core::epg::unix_now())) {
                return Ok(Json(guide_json(g)));
            }
        }
        let _ = portal.connect(&mut connection, grant.profile).await;
        let (reply, done) = oneshot::channel();
        portal.commands.send(Command::Epg { account: portal.key.clone(), channel: q.id, force:q.force, reply }).map_err(|_| Error::portal())?;
        let g = done.await.map_err(|_| Error::portal())?.map_err(|_| Error::portal())?;
        Ok(Json(guide_json(g)))
    }).await.map_err(|_| Error::internal())?
}

fn guide_json(g: media_hub_library::Guide) -> Value {
    json!({"fetched":g.fetched, "refresh_failed":g.refresh_failed,
        "programs":g.programs.into_iter().map(|p| json!({"start":p.start,"end":p.end,"title":p.title,"description":p.description})).collect::<Vec<_>>() })
}

// Cache observations per real portal identity (not profile or channel ID alone).
// Expire observations so provider changes can restore catch-up automatically.
const ARCHIVE_TTL: Duration = Duration::from_secs(24 * 60 * 60);
#[derive(Default)]
pub(crate) struct ArchiveCache {
    channels: Mutex<HashMap<(String, String), ArchiveEvidence>>,
}
struct ArchiveEvidence {
    expires: Instant,
    dates: HashMap<String, bool>,
    verified: bool,
    available: bool,
}
impl ArchiveCache {
    pub(crate) fn available(&self, scope: &str, channel: &str) -> bool {
        let cache = self.channels.lock().unwrap_or_else(|e| e.into_inner());
        cache.get(&(scope.to_owned(), channel.to_owned()))
            .filter(|entry| entry.expires > Instant::now()).is_none_or(|entry| entry.available)
    }
    // A positive day proves availability; a negative verdict needs every day
    // in the current seven-day window, without any failed request.
    fn observe(&self, scope: &str, channel: &str, window: &[String], day: &str, has_recordings: bool) -> (bool, bool, bool) {
        let now = Instant::now();
        let mut cache = self.channels.lock().unwrap_or_else(|e| e.into_inner());
        cache.retain(|_, entry| entry.expires > now);
        let entry = cache.entry((scope.to_owned(), channel.to_owned())).or_insert_with(|| ArchiveEvidence {
            expires: now + ARCHIVE_TTL, dates: HashMap::new(), verified: false, available: true,
        });
        let before = entry.available;
        if window.iter().any(|date| date == day) {
            entry.dates.retain(|date, _| window.contains(date));
            entry.dates.insert(day.to_owned(), has_recordings);
            let positive = entry.dates.values().any(|present| *present);
            let all_empty = window.len() == 7 && window.iter().all(|date| entry.dates.get(date) == Some(&false));
            entry.verified = positive || all_empty;
            entry.available = !all_empty;
            if entry.verified { entry.expires = now + ARCHIVE_TTL; }
        }
        (entry.available, entry.verified, before != entry.available)
    }
}
// Convert UTC epoch days into Gregorian calendar dates, without adding a
// date/time dependency. Accept the client's local today within one UTC day.
fn archive_date(days: i64) -> String {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}
fn archive_window(today: Option<&str>, now: i64) -> Vec<String> {
    let utc_day = now.div_euclid(86400);
    let end = (-1..=1).map(|offset| utc_day + offset)
        .find(|day| today == Some(archive_date(*day).as_str())).unwrap_or(utc_day);
    (end - 6..=end).map(archive_date).collect()
}

#[derive(Deserialize)]
pub struct ArchiveQuery { id: String, date: String, today: Option<String> }

pub async fn archive(State(app): State<Shared>, headers: HeaderMap, Query(q): Query<ArchiveQuery>) -> Result<Json<Value>> {
    let grant = api::auth(&app,&headers).await?;
    archive_channel(&app, &grant, &q.id).await?;
    let portal = app.portal(&grant);
    let mut connection = tokio::time::timeout(std::time::Duration::from_secs(10),portal.lock()).await.map_err(|_|Error::busy())?;
    portal.connect(&mut connection,grant.profile).await.map_err(|_|Error::portal())?;
    let scope = portal.archive_scope();
    let rows = archive_guide(&portal, grant.profile, q.id.clone(), q.date.clone()).await?;
    let window = archive_window(q.today.as_deref(), media_hub_core::epg::unix_now());
    let (available, verified, changed) = portal.archive_cache.observe(&scope, &q.id, &window, &q.date, !rows.is_empty());
    drop(connection);
    if changed { app.events.publish(grant.account.clone(), None, "catalog"); }
    Ok(Json(json!({"items":rows.into_iter().map(|p|json!({"id":p.id,"title":p.title,"start":p.start,"end":p.end})).collect::<Vec<_>>(),
        "catchup":available,"verified":verified})))
}

pub(crate) async fn archive_channel(app: &Shared, grant: &Grant, id: &str) -> Result<Entry> {
    let row = visible(app, grant, "live", id).await?;
    let raw: Value = serde_json::from_str(&row.item.raw).unwrap_or_default();
    if !media_hub_providers::stalker::archive_enabled(&raw) { return Err(Error::missing()); }
    Ok(row)
}

pub(crate) async fn archive_guide(
    portal: &crate::portals::Portal, profile: i64, channel: String, date: String,
) -> Result<Vec<media_hub_providers::stalker::ArchiveProgram>> {
    let (reply, done) = oneshot::channel();
    portal.commands.send(Command::ArchiveGuide { profile, channel, date, reply }).map_err(|_|Error::portal())?;
    done.await.map_err(|_|Error::portal())?.map_err(|_|Error::portal())
}

#[derive(Deserialize)]
pub struct SeriesQuery { id: String }

async fn series_status(app: &Shared, profile: i64, id: &str) -> Result<media_hub_library::SeriesStatus> {
    let id = id.to_owned();
    app.reads.run(move |db| db.series_status(profile, &id)).await.map_err(|_| Error::internal())
}

pub async fn series(State(app): State<Shared>, headers: HeaderMap, Query(q): Query<SeriesQuery>) -> Result<Json<Value>> {
    let grant = api::auth(&app, &headers).await?;
    let row = visible(&app, &grant, "series", &q.id).await?;
    let id = series_id(&row);
    let mut status = series_status(&app, grant.profile, &id).await?;
    if status.episodes.is_empty() {
        // A cold catalog entry is not an empty show. Fetch on demand using
        // the same server-side worker and persistence as explicit refresh.
        refresh_series(app.clone(), grant.clone(), id.clone(), true).await?;
        status = series_status(&app, grant.profile, &id).await?;
    }
    Ok(Json(json!({"complete":status.complete, "caught_up":status.caught_up(),
        "episodes":status.episodes.into_iter().map(|e| json!({"season":e.episode.season,"id":e.episode.id,
        "watch_id":e.episode.watch_id,"title":e.episode.title,"watched":e.watched,"position":e.position,
        "favorite":e.favorite})).collect::<Vec<_>>() })))
}

async fn refresh_series(app: Shared, grant: Grant, id: String, only_if_empty: bool) -> Result<usize> {
    let portal = app.portal(&grant);
    tokio::spawn(async move {
        // Wait for a current catalog or metadata operation, but bound queueing.
        let mut connection = tokio::time::timeout(std::time::Duration::from_secs(10), portal.lock())
            .await.map_err(|_| Error::busy())?;
        if only_if_empty {
            // Another client may have populated the hierarchy while we waited.
            let status = series_status(&app, grant.profile, &id).await?;
            if !status.episodes.is_empty() { return Ok(status.episodes.len()); }
        }
        portal.connect(&mut connection, grant.profile).await.map_err(|_| Error::portal())?;
        let (reply, done) = oneshot::channel();
        portal.commands.send(Command::SyncSeries(grant.profile, id, reply)).map_err(|_| Error::portal())?;
        let count = done.await.map_err(|_| Error::portal())?.map_err(|_| Error::portal())?;
        // A legitimately empty provider result must not trigger an endless
        // GET /series -> invalidation -> GET /series cycle.
        if !only_if_empty || count > 0 {
            app.events.publish(grant.account, None, "series");
        }
        Ok(count)
    }).await.map_err(|_| Error::internal())?
}

pub async fn sync_series(State(app): State<Shared>, headers: HeaderMap, Json(q): Json<SeriesQuery>) -> Result<Json<Value>> {
    let grant = api::auth(&app, &headers).await?;
    let row = visible(&app, &grant, "series", &q.id).await?;
    let count = refresh_series(app, grant, series_id(&row), false).await?;
    Ok(Json(json!({"count":count})))
}

#[derive(Deserialize)]
pub struct SearchQuery { q: String, limit: Option<u32>, #[serde(default)] offset: u32 }

pub async fn search(State(app): State<Shared>, headers: HeaderMap, Query(q): Query<SearchQuery>) -> Result<Json<Value>> {
    let grant = api::auth(&app, &headers).await?;
    let limit = q.limit.unwrap_or(50);
    if !(1..=200).contains(&limit) || q.q.len()>512 {return Err(Error::invalid());}
    let locked=grant.adult_session.is_none();
    let rows = app.reads.run(move |db| db.with_parental_lock(locked,|db|db.search(grant.profile, &q.q, limit, q.offset)))
        .await.map_err(|_| Error::internal())?;
    let portal = app.portal(&grant);
    let artwork_base = portal.artwork_base();
    Ok(Json(json!({"items":rows.into_iter().map(|row| api::entry(&app, row, &artwork_base, &portal)).collect::<Vec<_>>(),"limit":limit})))
}

#[derive(Deserialize)]
pub struct FavoriteQuery {
    kind: Option<String>,
    sort: Option<String>,
    limit: Option<u32>,
    #[serde(default)] offset: u32,
}

pub async fn favorites(State(app): State<Shared>, headers: HeaderMap, Query(q): Query<FavoriteQuery>) -> Result<Json<Value>> {
    let grant = api::auth(&app, &headers).await?;
    if let Some(kind) = q.kind.as_deref() { api::kind(kind)?; }
    let limit = q.limit.unwrap_or(200);
    if !(1..=200).contains(&limit) { return Err(Error::invalid()); }
    let portal = app.portal(&grant);
    media_hub_core::diagnostics::log(format_args!("favorites read kind={} limit={limit} offset={}", q.kind.as_deref().unwrap_or("all"),q.offset));
    let sort = api::browse_sort(q.sort.as_deref(),q.kind.as_deref())?;
    let locked=grant.adult_session.is_none();
    let account = portal.key.clone();
    let kind_filter = q.kind.clone();
    let (rows, progresses, season_counts) = app.reads.run(move |db| {
        let rows = db.with_parental_lock(locked,|db|db.server_favorite_entries_sorted(grant.profile, kind_filter.as_deref(), false, limit, q.offset, sort))?;
        let progresses = if kind_filter.as_deref() == Some("live") {
            Default::default()
        } else {
            db.resume_progresses(grant.profile, kind_filter.as_deref())?
        };
        let season_counts = if kind_filter.as_deref().is_none_or(|k| k == "series") {
            db.cached_season_counts(&account)?
        } else {
            Default::default()
        };
        Ok::<_, rusqlite::Error>((rows, progresses, season_counts))
    }).await.map_err(|_| Error::internal())?;
    media_hub_core::diagnostics::log(format_args!("favorites result rows={}",rows.len()));
    let artwork_base = portal.artwork_base();
    Ok(Json(json!(rows.into_iter().map(|r| {
        let progress = progresses.get(&(r.item.kind.clone(), r.item.id.clone())).copied();
        let seasons = if r.item.kind == "series" { season_counts.get(&series_id(&r)).copied() } else { None };
        api::entry_with_extras(&app, r, &artwork_base, &portal, progress, seasons)
    }).collect::<Vec<_>>())))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Favorite {kind:String,id:String,value:bool}

pub async fn favorite(State(app): State<Shared>, headers: HeaderMap, Json(q): Json<Favorite>) -> Result<Json<Value>> {
    let grant = api::auth(&app, &headers).await?;
    let kind = kind_name(api::kind(&q.kind)?);
    if !api::identifier(&q.id) {return Err(Error::invalid());}
    let events = app.events.clone();
    let portal = app.portal(&grant);
    let locked=grant.adult_session.is_none();
    let changed = app.store.run(move |db| {
        if db.with_parental_lock(locked,|db|db.entry(grant.profile,kind,&q.id))?.is_none(){return Ok(false);}
        db.favorite(grant.profile,kind,&q.id,q.value)?;
        events.publish(grant.account,Some(grant.profile),"favorites");
        Ok::<_,rusqlite::Error>(true)
    }).await.map_err(|_| Error::internal())?;
    if !changed {return Err(Error::missing());}
    portal.favorite_sync.notify_one();
    Ok(Json(json!({"updated":true})))
}

pub async fn portal_favorites(State(app): State<Shared>, headers: HeaderMap) -> Result<Json<Value>> {
    let grant=api::auth(&app,&headers).await?;
    let locked=grant.adult_session.is_none();
    let rows=app.reads.run(move |db| db.with_parental_lock(locked,|db|db.server_favorite_entries(grant.profile,None,true,200,0)))
        .await.map_err(|_|Error::internal())?;
    let portal = app.portal(&grant);
    let artwork_base = portal.artwork_base();
    Ok(Json(json!(rows.into_iter().map(|r| api::entry(&app, r, &artwork_base, &portal)).collect::<Vec<_>>())))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortalFavorite {kind:String, toggle:Option<String>}

pub async fn refresh_portal_favorites(State(app):State<Shared>,headers:HeaderMap,Json(q):Json<PortalFavorite>) -> Result<Json<Value>> {
    let grant=api::auth(&app,&headers).await?;
    let kind=api::kind(&q.kind)?;
    if let Some(id)=q.toggle {
        let row=visible(&app,&grant,kind_name(kind),&id).await?;
        let portal=app.portal(&grant);
        let events=app.events.clone();
        app.store.run(move |db| {
            db.favorite(grant.profile,kind_name(kind),&id,!row.favorite)?;
            events.publish(grant.account,Some(grant.profile),"favorites");
            Ok::<_,rusqlite::Error>(())
        }).await.map_err(|_|Error::internal())?;
        portal.favorite_sync.notify_one();
        return Ok(Json(json!({"scheduled":true})));
    }
    let count = fetch_portal_favorites(app, grant, kind, None, false).await?;
    Ok(Json(json!({"count":count})))
}

async fn fetch_portal_favorites(app: Shared, grant: Grant, kind: media_hub_providers::stalker::Kind,
                                toggle: Option<String>, only_stale: bool) -> Result<usize> {
    let portal=app.portal(&grant);
    tokio::spawn(async move {
        let mut connection=tokio::time::timeout(std::time::Duration::from_secs(10), portal.lock())
            .await.map_err(|_|Error::busy())?;
        if only_stale {
            let account=portal.key.clone();
            let vod=kind!=media_hub_providers::stalker::Kind::Live;
            if app.store.run(move |db| db.portal_favorites_fresh(&account,vod))
                .await.map_err(|_|Error::internal())? == Some(true) { return Ok(0); }
        }
        portal.connect(&mut connection,grant.profile).await.map_err(|_|Error::portal())?;
        let (reply,done)=oneshot::channel();
        portal.commands.send(Command::PortalFavorites{account:portal.key.clone(),kind,toggle,reply})
            .map_err(|_|Error::portal())?;
        let count=done.await.map_err(|_|Error::portal())?.map_err(|_|Error::portal())?;
        Ok(count)
    }).await.map_err(|_|Error::internal())?
}

pub(crate) async fn reconcile_once(app: &Shared, grant: &Grant, kind: media_hub_providers::stalker::Kind) -> Result<bool> {
    let _trace=media_hub_core::diagnostics::Span::new("favorites.reconcile");
    media_hub_core::diagnostics::log(format_args!("favorites reconcile kind={}",kind_name(kind)));
    let portal=app.portal(grant);
    let mut connection=tokio::time::timeout(std::time::Duration::from_secs(10),portal.lock())
        .await.map_err(|_|Error::busy())?;
    let account=portal.key.clone();
    let vod=kind!=media_hub_providers::stalker::Kind::Live;
    let importing=app.reads.run(move |db| db.needs_favorite_import(&account,vod))
        .await.map_err(|_|Error::internal())?;
    portal.connect(&mut connection,grant.profile).await.map_err(|_|Error::portal())?;
    let (reply,done)=oneshot::channel();
    portal.commands.send(Command::ReconcileFavorites{account:portal.key.clone(),
        default_profile:grant.base_profile,kind,reply}).map_err(|_|Error::portal())?;
    let result=done.await.map_err(|_|Error::portal())?.map_err(|_|Error::portal());
    if importing {
        let account=portal.key.clone();
        if app.reads.run(move |db| db.needs_favorite_import(&account,vod)).await == Ok(false) {
            app.events.publish(grant.account.clone(),Some(grant.base_profile),"favorites");
        }
    }
    result
}

/// One reconciler per portal. The durable profile union is the source of
/// truth; failed or interrupted writes are retried after restart.
pub async fn maintain_favorites(app: Shared, grant: Grant) {
    let portal=app.portal(&grant);
    let mut shutdown=app.shutdown.subscribe();
    let mut delay=std::time::Duration::from_secs(5);
    loop {
        if *shutdown.borrow() { break; }
        tokio::select! {
            _=shutdown.changed()=>break,
            _=portal.favorite_sync.notified()=>{},
            _=tokio::time::sleep(delay)=>{},
        }
        if *shutdown.borrow() { break; }
        let mut complete=true;
        for kind in [media_hub_providers::stalker::Kind::Movie,media_hub_providers::stalker::Kind::Live] {
            if *shutdown.borrow() { return; }
            match reconcile_once(&app,&grant,kind).await {
                Ok(done)=>complete &= done,
                Err(_)=>{ complete=false; eprintln!("portal favorites sync deferred"); }
            }
        }
        delay=std::time::Duration::from_secs(if complete {300} else {30});
    }
}

#[cfg(test)]
mod archive_availability_tests {
    use super::*;
    #[test]
    fn seven_successful_empty_dates_required_and_portals_are_isolated() {
        let cache = ArchiveCache::default();
        let days = archive_window(Some("2024-03-01"), 1709251200);
        assert_eq!(days.first().unwrap(), "2024-02-24");
        assert_eq!(days.last().unwrap(), "2024-03-01");
        for day in &days[..6] {
            assert_eq!(cache.observe("portal-a", "42", &days, day, false), (true, false, false));
        }
        assert!(cache.available("portal-a", "42"));
        assert_eq!(cache.observe("portal-a", "42", &days, &days[6], false), (false, true, true));
        assert!(!cache.available("portal-a", "42"));
        assert!(cache.available("portal-b", "42"));
        assert!(cache.available("portal-a", "43"));
        assert_eq!(cache.observe("portal-a", "42", &days, &days[3], true), (true, true, true));
        assert!(cache.available("portal-a", "42"));
    }
    #[test]
    fn missing_day_and_positive_recording_prevent_suppression() {
        let cache = ArchiveCache::default();
        let days = archive_window(None, 1709251200);
        for day in &days[1..] { cache.observe("portal", "1", &days, day, false); }
        assert!(cache.available("portal", "1"));
        assert_eq!(cache.observe("portal", "1", &days, &days[0], true), (true, true, false));
    }
}
