//! Client-owned playback leases; provider commands and watch persistence stay in shared core.
use crate::{api::{self, Error, Result}, media, portals::Portal, state::{App, Grant, Shared}};
use axum::{extract::{Path, State}, http::{HeaderMap, header}, response::IntoResponse, Json};
use iptv_core::{Command, Episode, PlaybackSession, Selection};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Arc, time::{Duration, Instant}};
use tokio::sync::{Mutex, oneshot};

const LEASE: Duration = Duration::from_secs(120);
pub type Sessions = HashMap<String, Mutex<Option<Active>>>;

pub struct Active {
    id: i64,
    portal: Arc<Portal>,
    link: PlaybackSession,
    grant: Grant,
    last: Instant,
    progress: Progress,
    _account_slot: tokio::sync::OwnedSemaphorePermit,
    request_key: Option<String>,
    selection: Start,
    descriptor: Value,
}
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Progress {
    position: i64,
    duration: i64,
    played: i64,
    #[serde(default)] finished: bool,
}
impl Progress {
    fn valid(self) -> bool { self.position>=0 && self.duration>=0 && self.played>=0 }
}
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start { kind:String, id:String, season:Option<String>, episode:Option<String> }

pub async fn start(State(app): State<Shared>, headers: HeaderMap, Json(q): Json<Start>) -> Result<impl IntoResponse> {
    let grant = api::auth(&app, &headers).await?;
    if !matches!(q.kind.as_str(),"live"|"movie"|"series") ||
        (q.kind=="series") != (q.season.is_some() && q.episode.is_some()) ||
        (q.kind!="series" && (q.season.is_some() || q.episode.is_some())) {
        return Err(Error::invalid());
    }
    let key = headers.get("idempotency-key").map(|v| v.to_str().ok().filter(|v|api::identifier(v) && v.len()<=128).map(str::to_owned).ok_or_else(Error::invalid)).transpose()?;
    // A task owns the lease even if the initiating HTTP client disconnects.
    let result = tokio::spawn(async move {
        let mut slot = app.sessions[&grant.client].try_lock().map_err(|_| Error::busy())?;
        if let Some(active)=slot.as_mut() {
            if active.grant.profile == grant.profile && key.is_some() && active.request_key==key {
                if active.selection!=q {return Err(Error::conflict());}
                active.last=Instant::now();
                return Ok(active.descriptor.clone());
            }
            return Err(Error::busy());
        }
        let _trace=iptv_core::diagnostics::Span::new("playback.start");
        iptv_core::diagnostics::log(format_args!("playback selection kind={}",q.kind));
        let selection=q.clone();
        let row = media::visible(&app,&grant,&q.kind,&q.id).await?;
        let portal = app.portal(&grant);
        // Do not assume the provider supports simultaneous streams for one device identity.
        let account_slot = portal.playback_slot.clone().try_acquire_owned().map_err(|_|Error::busy())?;
        // Metadata and guide requests can already be running when Play is pressed.
        let mut connection = tokio::time::timeout(Duration::from_secs(10), portal.lock())
            .await.map_err(|_| Error::busy())?;
        portal.connect(&mut connection,grant.profile).await.map_err(|_| Error::portal())?;
        let mut title = row.item.title.clone();
        let mut watch_id = row.item.id.clone();
        let mut watch_kind = q.kind.clone();
        let episode = if let (Some(season),Some(id)) = (q.season,q.episode) {
            if !api::identifier(&season) || !api::identifier(&id) {return Err(Error::invalid());}
            let movie = media::series_id(&row);
            // A selected episode is usually already in the indexed hierarchy.
            // Keep the provider lookup as a fallback for missing cached nodes.
            let (account, cached_movie, cached_season, cached_id) =
                (portal.key.clone(), movie.clone(), season.clone(), id.clone());
            let cached = app.store.run(move |db| {
                if !db.cached_series_nodes(&account, &cached_movie, None)?
                    .is_some_and(|nodes| nodes.iter().any(|node| node.id == cached_season)) {
                    return Ok::<_, rusqlite::Error>(None);
                }
                Ok(db.cached_series_nodes(&account, &cached_movie, Some(&cached_season))?
                    .and_then(|nodes| nodes.into_iter().find(|node| node.id == cached_id)))
            }).await.map_err(|_| Error::internal())?;
            let (episode_title, number) = if let Some(node) = cached {
                (node.title, node.number)
            } else {
                let (reply,done) = oneshot::channel();
                portal.commands.send(Command::SeriesEntries(grant.profile,movie.clone(),None,reply)).map_err(|_|Error::portal())?;
                let seasons = done.await.map_err(|_|Error::portal())?.map_err(|_|Error::portal())?;
                if !seasons.iter().any(|s|s.id==season) {return Err(Error::missing());}
                let (reply,done) = oneshot::channel();
                portal.commands.send(Command::SeriesEntries(grant.profile,movie.clone(),Some(season.clone()),reply)).map_err(|_|Error::portal())?;
                let entries = done.await.map_err(|_|Error::portal())?.map_err(|_|Error::portal())?;
                let e = entries.into_iter().find(|e|e.id==id).ok_or_else(Error::missing)?;
                (e.title, e.number)
            };
            watch_id = json!([movie,season,id]).to_string();
            watch_kind = "episode".into();
            title = episode_title;
            Some(Episode {movie,season,id,number})
        } else {None};
        let resolving=iptv_core::diagnostics::Span::new("playback.resolve_link");
        let (reply,done) = oneshot::channel();
        portal.commands.send(Command::Play(grant.profile,Selection{entry:row,episode},reply)).map_err(|_| Error::portal())?;
        let (link,accept) = done.await.map_err(|_|Error::portal())?.map_err(|_|Error::portal())?;
        drop(resolving);
        let profile = grant.profile;
        let (id,resume) = app.store.run(move |db| {
            let resume = db.watch_state(profile,&watch_kind,&watch_id)?.map_or(0, |(p,_)|p);
            let id = db.begin_session(profile,&watch_kind,&watch_id,&title)?;
            Ok::<_,rusqlite::Error>((id,resume))
        }).await.map_err(|_|Error::internal())?;
        let response = json!({"id":id,"url":link.playback().url.as_str(),
            "user_agent":link.playback().media_user_agent,"resume":resume,"lease_seconds":LEASE.as_secs()});
        // Accept only after the durable watch session exists. Otherwise core releases the link.
        accept.send(()).map_err(|_|Error::portal())?;
        drop(connection);
        *slot = Some(Active{id,portal,link,grant:grant.clone(),last:Instant::now(),progress:Progress { position: resume, ..Progress::default() },_account_slot:account_slot,request_key:key,selection,descriptor:response.clone()});
        Ok::<_,Error>(response)
    }).await.map_err(|_|Error::internal())??;
    Ok(([(header::CACHE_CONTROL,"no-store")],Json(result)))
}

async fn persist(app:&App, active:&Active, end:bool) -> Result<()> {
    let id=active.id;
    let p=active.progress;
    let grant=active.grant.clone();
    let events=app.events.clone();
    app.store.run(move |db| {
        db.checkpoint_session(id,p.position,p.duration,p.played,p.finished,end)?;
        events.publish(grant.account,Some(grant.profile),"watch");
        Ok::<_,rusqlite::Error>(())
    }).await.map_err(|_|Error::internal())
}

async fn release(app:&App, active:Active) -> Result<()> {
    let result=persist(app,&active,true).await;
    // Always release, including on database errors, via the originating portal worker.
    let sent=active.portal.commands.send(Command::Finish(active.link,Some(active.progress.position as u64)));
    result?;
    sent.map_err(|_|Error::portal())
}

pub async fn checkpoint(State(app):State<Shared>,headers:HeaderMap,Path(id):Path<i64>,Json(p):Json<Progress>) -> Result<Json<Value>> {
    let grant=api::auth(&app,&headers).await?;
    if !p.valid(){return Err(Error::invalid());}
    let mut slot=app.sessions[&grant.client].lock().await;
    let active=slot.as_mut().filter(|a|a.id==id && a.grant.profile==grant.profile).ok_or_else(Error::missing)?;
    if p.played<active.progress.played{return Err(Error::invalid());}
    active.progress=p;
    active.last=Instant::now();
    persist(&app,active,false).await?;
    Ok(Json(json!({"updated":true})))
}

pub async fn stop(State(app):State<Shared>,headers:HeaderMap,Path(id):Path<i64>) -> Result<Json<Value>> {
    let grant=api::auth(&app,&headers).await?;
    tokio::spawn(async move {
        let mut slot=app.sessions[&grant.client].lock().await;
        if !slot.as_ref().is_some_and(|a|a.id==id && a.grant.profile==grant.profile){return Err(Error::missing());}
        release(&app,slot.take().unwrap()).await?;
        Ok(Json(json!({"closed":true})))
    }).await.map_err(|_|Error::internal())?
}

pub async fn close_all(app:&App) {
    for slot in app.sessions.values() {
        let mut slot=slot.lock().await;
        if let Some(active)=slot.take(){let _=release(app,active).await;}
    }
}

pub async fn reap(app:Shared) {
    let mut shutdown=app.shutdown.subscribe();
    let mut ticks=tokio::time::interval(Duration::from_secs(15));
    loop {
        if *shutdown.borrow(){break;}
        tokio::select! {
            _=shutdown.changed()=>break,
            _=ticks.tick()=>{
                for slot in app.sessions.values(){
                    if let Ok(mut slot)=slot.try_lock(){
                        if slot.as_ref().is_some_and(|a|a.last.elapsed()>=LEASE){
                            let _=release(&app,slot.take().unwrap()).await;
                        }
                    }
                }
            }
        }
    }
}

pub async fn describe(State(app):State<Shared>,headers:HeaderMap,Path(id):Path<i64>) -> Result<impl IntoResponse> {
    let grant=api::auth(&app,&headers).await?;
    let slot=app.sessions[&grant.client].lock().await;
    let active=slot.as_ref().filter(|a|a.id==id && a.grant.profile==grant.profile).ok_or_else(Error::missing)?;
    Ok(([(header::CACHE_CONTROL,"no-store")],Json(active.descriptor.clone())))
}
