use crate::{Catalog,Player,Store,PortalSender,Command};
use gtk::{glib,prelude::*};
use iptv_core::playback::{PlaybackEngine,Aspect,TrackKind,skip_target};
use std::{rc::Rc,cell::Cell,time::Duration};
use tokio::sync::oneshot;

fn button(row:&gtk::Box,label:&str,action:impl Fn()+'static)->gtk::Button{
    let b=gtk::Button::with_label(label);row.append(&b);b.connect_clicked(move |_|action());b
}
pub fn install(window:&gtk::ApplicationWindow,right:&gtk::Box,_picture:&gtk::Picture,split:&gtk::Paned,catalog:&Rc<Catalog>,portal_bar:&gtk::Box,footer:&gtk::Box,player:Rc<Player>,store:Store,portal:PortalSender){
    let panel=gtk::Box::new(gtk::Orientation::Vertical,4);
    right.append(&panel);
    let status=gtk::Label::new(None);status.set_wrap(true);panel.append(&status);
    let seek=gtk::Scale::with_range(gtk::Orientation::Horizontal,0.0,1.0,1.0);
    seek.set_draw_value(false);panel.append(&seek);
    let updating=Rc::new(Cell::new(false));
    {let (p,u,status)=(player.clone(),updating.clone(),status.clone());seek.connect_change_value(move|_,_,v|{
        if !u.get(){if let Err(e)=p.seek(v.max(0.0) as u64){status.set_text(&e);}}
        glib::Propagation::Proceed
    });}
    let row=gtk::Box::new(gtk::Orientation::Horizontal,4);panel.append(&row);
    for (label,delta) in [("-10s",-10),("+30s",30)] {
        let (p,status)=(player.clone(),status.clone());button(&row,label,move||{let s=p.status();if let Err(e)=p.seek(skip_target(s.position.unwrap_or(0),s.duration,delta)){status.set_text(&e);}});
    }
    for (label,direction) in [("Previous",-1),("Next",1)]{let p=player.clone();button(&row,label,move||p.navigate(direction));}
    {let p=player.clone();button(&row,"Retry",move||p.retry());}
    let speed=gtk::ComboBoxText::new();for v in ["0.5","0.75","1","1.25","1.5","2"]{speed.append(Some(v),v);}speed.set_active_id(Some("1"));row.append(&speed);
    {let(p,status,u)=(player.clone(),status.clone(),updating.clone());speed.connect_changed(move|c|{if !u.get(){if let Some(v)=c.active_id().and_then(|v|v.parse::<f64>().ok()){if let Err(e)=p.rate(v){status.set_text(&e);}}}});}
    let row2=gtk::Box::new(gtk::Orientation::Horizontal,4);panel.append(&row2);
    let volume=gtk::Scale::with_range(gtk::Orientation::Horizontal,0.0,100.0,1.0);volume.set_hexpand(true);row2.append(&volume);
    let mute=gtk::CheckButton::with_label("Mute");row2.append(&mute);
    let autoplay=gtk::CheckButton::with_label("Auto next");row2.append(&autoplay);
    let aspect=gtk::ComboBoxText::new();for v in ["Fit","Stretch","Fill"]{aspect.append_text(v);}row2.append(&aspect);
    {let(p,u)=(player.clone(),updating.clone());volume.connect_value_changed(move|v|{if !u.get(){let _=p.volume(v.value()/100.0);}});}
    {let(p,u)=(player.clone(),updating.clone());mute.connect_toggled(move|v|{if !u.get(){let _=p.mute(v.is_active());}});}
    {let(p,u)=(player.clone(),updating.clone());autoplay.connect_toggled(move|v|{if !u.get(){p.set_autoplay(v.is_active());}});}
    {let(p,u)=(player.clone(),updating.clone());aspect.connect_changed(move|v|{if !u.get(){let _=p.aspect(match v.active(){Some(1)=>Aspect::Stretch,Some(2)=>Aspect::Fill,_=>Aspect::Fit});}});}
    let row3=gtk::Box::new(gtk::Orientation::Horizontal,4);panel.append(&row3);
    for (label,kind) in [("Audio",TrackKind::Audio),("Subtitles",TrackKind::Subtitle)] {
        let(p,w,status)=(player.clone(),window.downgrade(),status.clone());button(&row3,label,move||{
            let Some(w)=w.upgrade()else{return;};let d=gtk::Dialog::builder().title(label).transient_for(&w).modal(true).build();
            d.add_button("Close",gtk::ResponseType::Close);
            let area=d.content_area();
            if kind==TrackKind::Subtitle{let(p,status)=(p.clone(),status.clone());button(&area,"Off",move||{if let Err(e)=p.select_track(kind,None){status.set_text(&e);}});}
            for t in p.tracks(kind){let(p,status)=(p.clone(),status.clone());button(&area,&t.label,move||{if let Err(e)=p.select_track(kind,Some(t.index)){status.set_text(&e);}});}
            d.connect_response(|d,_|d.close());d.present();
        });
    }
    {let(p,w)=(player.clone(),window.downgrade());button(&row3,"Languages",move||{
        let Some(w)=w.upgrade()else{return;};let d=gtk::Dialog::builder().title("Preferred languages").transient_for(&w).modal(true).build();d.add_button("Save",gtk::ResponseType::Accept);d.add_button("Cancel",gtk::ResponseType::Cancel);
        let a=gtk::Entry::builder().placeholder_text("Audio language code").build();let s=gtk::Entry::builder().placeholder_text("Subtitle language code or off").build();let prefs=p.preferences_snapshot();a.set_text(&prefs.audio_language);s.set_text(&prefs.subtitle_language);d.content_area().append(&a);d.content_area().append(&s);
        let p=p.clone();d.connect_response(move|d,r|{if r==gtk::ResponseType::Accept{p.set_languages(a.text().to_string(),s.text().to_string());}d.close();});d.present();
    });}
    {let(w,split,toolbar,portal_bar,footer)=(window.downgrade(),split.clone(),catalog.toolbar.clone(),portal_bar.clone(),footer.clone());button(&row3,"Fullscreen",move||{if let Some(w)=w.upgrade(){let full=!w.is_fullscreen();if full{w.fullscreen();}else{w.unfullscreen();}if let Some(child)=split.start_child(){child.set_visible(!full);}toolbar.set_visible(!full);portal_bar.set_visible(!full);footer.set_visible(!full);}});}
    {let(p,c,w,portal,status)=(player.clone(),catalog.clone(),window.downgrade(),portal.clone(),status.clone());button(&row3,"Program guide",move||{
        let channel=p.current().map(|(_,s)|s.entry).filter(|e|e.item.kind=="live").or_else(||c.selected_entry().filter(|e|e.item.kind=="live"));
        let Some(channel)=channel else{status.set_text("Select a live channel.");return;};let Some(w)=w.upgrade()else{return;};
        let d=gtk::Dialog::builder().title("Program guide").transient_for(&w).modal(true).default_width(600).default_height(400).build();d.add_button("Close",gtk::ResponseType::Close);d.connect_response(|d,_|d.close());
        let text=gtk::Label::new(Some("Loading guide…"));text.set_wrap(true);text.set_xalign(0.0);d.content_area().append(&gtk::ScrolledWindow::builder().child(&text).vexpand(true).build());
        let request=Rc::new({let(portal,text,id)=(portal.clone(),text.clone(),channel.item.id.clone());move|force|{let(reply,response)=oneshot::channel();if portal.send(Command::Epg(id.clone(),force,reply)).is_err(){text.set_text("Portal unavailable");return;}let text=text.clone();glib::MainContext::default().spawn_local(async move{match response.await{Ok(Ok(g))=>{let(now,next)=g.now_next(iptv_core::epg::unix_now());let mut lines=vec![format!("Now: {}",now.map_or("Unavailable",|p|p.title.as_str())),format!("Next: {}",next.map_or("Unavailable",|p|p.title.as_str()))];if g.refresh_failed{lines.push("Refresh failed — cached guide".into());}for p in g.programs{let time=glib::DateTime::from_unix_local(p.start).ok().and_then(|t|t.format("%a %H:%M").ok()).map(|t|t.to_string()).unwrap_or_default();lines.push(format!("{}  {}\n{}",time,p.title,p.description));}text.set_text(&lines.join("\n\n"));},Ok(Err(e))=>text.set_text(&e),Err(_)=>text.set_text("Guide request canceled")}});}});
        request(false);button(&d.content_area(),"Refresh",{let request=request.clone();move||request(true)});d.present();
    });}
    let weak=panel.downgrade();let c=Rc::downgrade(catalog);let p=Rc::downgrade(&player);let loaded=Rc::new(Cell::new(None::<i64>));
    glib::timeout_add_local(Duration::from_secs(1),move||{
        let(Some(_),Some(p),Some(c))=(weak.upgrade(),p.upgrade(),c.upgrade())else{return glib::ControlFlow::Break;};
        if let Some(profile)=c.profile(){if loaded.get()!=Some(profile){loaded.set(Some(profile));let(p,c,store)=(p.clone(),c.clone(),store.clone());glib::MainContext::default().spawn_local(async move{if let Ok(pref)=iptv_core::playback::preferences(&store,profile).await{if c.profile()==Some(profile){p.apply_preferences(profile,pref);}}});}}
        let s=p.status();let pref=p.preferences_snapshot();updating.set(true);
        seek.set_sensitive(s.seekable&&s.duration.is_some());seek.set_range(0.0,s.duration.unwrap_or(1).max(1) as f64);seek.set_value(s.position.unwrap_or(0) as f64);volume.set_value(s.volume*100.0);mute.set_active(s.muted);autoplay.set_active(pref.autoplay);aspect.set_active(Some(match pref.aspect{Aspect::Fit=>0,Aspect::Stretch=>1,Aspect::Fill=>2}));speed.set_active_id(Some(&s.rate.to_string()));updating.set(false);
        status.set_text(&format!("{:?} · {} / {} s · {}x · {} · {} / {}",p.phase(),s.position.unwrap_or(0),s.duration.map(|v|v.to_string()).unwrap_or("?".into()),s.rate,s.resolution.map(|(w,h)|format!("{w}×{h}")).unwrap_or_default(),s.video_codec.unwrap_or_default(),s.audio_codec.unwrap_or_default()));glib::ControlFlow::Continue
    });
}
