//! Minimal GTK controls for exercising shared personalization services.
use crate::{Catalog,Command,PortalSender,Store,Player,SeriesBrowser,PortalSettings};
use gtk::{glib,prelude::*};
use media_hub_library::{Named,PersonalItem,PersonalView};
use media_hub_providers::stalker::{video_id, Kind};
use std::{cell::{Cell,RefCell},rc::Rc,path::PathBuf};
use tokio::sync::oneshot;

fn dialog(parent:&gtk::ApplicationWindow,title:&str)->gtk::Dialog{
    let d=gtk::Dialog::builder().title(title).transient_for(parent).modal(true).destroy_with_parent(true).default_width(720).default_height(460).build();
    d.add_button("Close",gtk::ResponseType::Close);
    d.connect_response(|d,_|d.close());
    d
}
fn button(row:&gtk::Box,label:&str,action:impl Fn()+'static){
    let b=gtk::Button::with_label(label);row.append(&b);b.connect_clicked(move |_|action());
}
fn list(area:&gtk::Box)->gtk::ListBox{
    let list=gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::Single);
    area.append(&gtk::ScrolledWindow::builder().child(&list).vexpand(true).min_content_height(220).build());
    list
}
fn replace(list:&gtk::ListBox,labels:impl IntoIterator<Item=String>){
    while let Some(child)=list.first_child(){list.remove(&child);}
    for title in labels{let l=gtk::Label::new(Some(&title));l.set_xalign(0.0);list.append(&l);}
}
fn selected<T:Clone>(list:&gtk::ListBox,rows:&RefCell<Vec<T>>)->Option<T>{
    rows.borrow().get(list.selected_row()?.index() as usize).cloned()
}

pub fn install(parent:&gtk::ApplicationWindow,toolbar:&gtk::Box,catalog:Rc<Catalog>,store:Store,portal:PortalSender,player:Option<Rc<Player>>,series:Rc<SeriesBrowser>,settings_path:PathBuf){
    let bar=gtk::Box::new(gtk::Orientation::Horizontal,6);
    toolbar.append(&bar);
    {
        let (parent,catalog,store,player,series,settings_path)=(parent.downgrade(),catalog.clone(),store.clone(),player.clone(),series.clone(),settings_path.clone());
        button(&bar,"Profiles",move||{
            if let Some(parent)=parent.upgrade(){profiles(&parent,catalog.clone(),store.clone(),player.clone(),series.clone(),settings_path.clone());}
        });
    }
    {
        let (parent,catalog,store,portal,player,series)=(parent.downgrade(),catalog.clone(),store.clone(),portal.clone(),player.clone(),series.clone());
        button(&bar,"Personal library",move||{
            if let Some(parent)=parent.upgrade(){library(&parent,catalog.clone(),store.clone(),portal.clone(),player.clone(),series.clone());}
        });
    }
    {
        let (parent,catalog,store,player,series)=(parent.downgrade(),catalog.clone(),store.clone(),player.clone(),series.clone());
        button(&bar,"Collections",move||{
            if let Some(parent)=parent.upgrade(){collections(&parent,catalog.clone(),store.clone(),player.clone(),series.clone());}
        });
    }
    for (label, toggle) in [("Sync portal favorites", false), ("Toggle portal favorite", true)] {
        let (catalog, portal) = (catalog.clone(), portal.clone());
        button(&bar, label, move || {
            let Some(account) = catalog.account() else { return; };
            let requests = if toggle {
                let Some(entry) = catalog.selected_entry() else { return; };
                match entry.item.kind.as_str() {
                    "live" => vec![("Live", Kind::Live, Some(entry.item.id))],
                    "movie" | "series" => {
                        let raw = serde_json::from_str(&entry.item.raw).unwrap_or_default();
                        vec![("Movies and series", Kind::Movie, Some(video_id(&raw).unwrap_or(entry.item.id)))]
                    }
                    _ => return,
                }
            } else {
                vec![("Live", Kind::Live, None), ("Movies and series", Kind::Movie, None)]
            };
            let (catalog, portal) = (catalog.clone(), portal.clone());
            glib::MainContext::default().spawn_local(async move {
                let mut status = Vec::new();
                for (label, kind, toggle) in requests {
                    let (reply, response) = oneshot::channel();
                    if portal.send(Command::PortalFavorites { account: account.clone(), kind, toggle, reply }).is_err() {
                        status.push("Portal worker unavailable".into());
                        break;
                    }
                    let message = match response.await {
                        Ok(Ok(n)) => format!("{n} favorites"),
                        Ok(Err(error)) => error,
                        Err(_) => "Request canceled".into(),
                    };
                    status.push(format!("{label} · {message}"));
                }
                if catalog.account().as_deref() == Some(&account) {
                    catalog.activity.set_text(&status.join(" | "));
                }
            });
        });
    }
}

fn profiles(parent:&gtk::ApplicationWindow,catalog:Rc<Catalog>,store:Store,player:Option<Rc<Player>>,series:Rc<SeriesBrowser>,settings_path:PathBuf){
    let (Some(account),Some(current))=(catalog.account(),catalog.profile()) else{return;};
    let d=dialog(parent,"Profiles");
    let area=d.content_area();
    let status=gtk::Label::new(None);
    area.append(&status);
    let list=list(&area);
    let name=gtk::Entry::builder().placeholder_text("Profile name").build();area.append(&name);
    let actions=gtk::Box::new(gtk::Orientation::Horizontal,6);area.append(&actions);
    let rows=Rc::new(RefCell::new(Vec::<Named>::new()));
    let refresh:Rc<dyn Fn()>=Rc::new({
        let (store,account,rows,list,status)=(store.clone(),account.clone(),rows.clone(),list.clone(),status.clone());
        move||{
            let (store,account,rows,list,status)=(store.clone(),account.clone(),rows.clone(),list.clone(),status.clone());
            glib::MainContext::default().spawn_local(async move{
                match store.run(move|db|db.profiles(&account)).await{
                    Ok(data)=>{replace(&list,data.iter().map(|p|format!("{}{}",p.name,if p.id==current{" (active)"}else{""})));rows.replace(data);}
                    Err(e)=>status.set_text(&e),
                }
            });
        }
    });
    refresh();
    for (label,mode) in [("Create",0),("Rename selected",1),("Switch to selected",2),("Delete inactive profile",3)]{
        let (store,account,rows,list,name,status,refresh,catalog,player,series,settings_path,weak)=(store.clone(),account.clone(),rows.clone(),list.clone(),name.clone(),status.clone(),refresh.clone(),catalog.clone(),player.clone(),series.clone(),settings_path.clone(),d.downgrade());
        button(&actions,label,move||{
            let typed=name.text().trim().to_owned();
            let picked=selected(&list,&rows);
            if mode<=1 && typed.is_empty(){status.set_text("Enter a name.");return;}
            if mode!=0 && picked.is_none(){return;}
            if mode==3 && (picked.as_ref().is_some_and(|p|p.id==current)||typed!=picked.as_ref().unwrap().name){status.set_text("To delete an inactive profile, type its exact name first.");return;}
            let (store,account,status,refresh,catalog,player,series,settings_path,weak)=(store.clone(),account.clone(),status.clone(),refresh.clone(),catalog.clone(),player.clone(),series.clone(),settings_path.clone(),weak.clone());
            glib::MainContext::default().spawn_local(async move{
                let a=account.clone();
                let result=match mode{
                    0=>store.run(move|db|db.profile(&a,&typed)).await.map(|_|None),
                    1=>{
                        let p=picked.unwrap();
                        let id=p.id;
                        let new_name=typed.clone();
                        store.run(move|db|db.rename_profile(&a,id,&typed)).await.map(|_|if id==current{Some((id,new_name))}else{None})
                    }
                    3=>{let p=picked.unwrap();store.run(move|db|db.delete_profile(&a,p.id,current)).await.map(|_|None)}
                    _=>{let p=picked.unwrap();Ok(Some((p.id,p.name)))}
                };
                match result{
                    Ok(Some((id,name)))=>{
                        if catalog.account().as_deref()!=Some(account.as_str()){return;}
                        let save=(||->Result<(),String>{
                            let mut config=PortalSettings::load(&settings_path).map_err(|e|e.to_string())?.ok_or("Portal settings missing")?;
                            config.profile=name;config.save(&settings_path).map_err(|e|e.to_string())
                        })();
                        if let Err(e)=save{status.set_text(&e);return;}
                        if let Some(player)=&player{player.stop();}
                        series.close();catalog.switch_profile(id);
                        if let Some(d)=weak.upgrade(){d.close();}
                    }
                    Ok(None)=>refresh(),
                    Err(e)=>status.set_text(&e),
                }
            });
        });
    }
    d.present();
}

fn library(parent:&gtk::ApplicationWindow,catalog:Rc<Catalog>,store:Store,portal:PortalSender,player:Option<Rc<Player>>,series:Rc<SeriesBrowser>){
    let Some(profile)=catalog.profile() else{return;};
    let d=dialog(parent,"Personal library");
    let area=d.content_area();
    let bar=gtk::Box::new(gtk::Orientation::Horizontal,4);area.append(&bar);
    let status=gtk::Label::new(Some("Choose a view."));area.append(&status);
    let list=list(&area);
    let rows=Rc::new(RefCell::new(Vec::<PersonalItem>::new()));
    let view=Rc::new(Cell::new(PersonalView::Recent));
    let generation=Rc::new(Cell::new(0u64));
    let refresh:Rc<dyn Fn()>=Rc::new({
        let (store,list,rows,view,status,generation)=(store.clone(),list.clone(),rows.clone(),view.clone(),status.clone(),generation.clone());
        move||{
            let (store,list,rows,status,generation)=(store.clone(),list.clone(),rows.clone(),status.clone(),generation.clone());
            let v=view.get();let g=generation.get()+1;generation.set(g);
            rows.borrow_mut().clear();replace(&list,std::iter::empty());status.set_text("Loading…");
            glib::MainContext::default().spawn_local(async move{
                let result=store.run(move|db|db.personal_items(profile,v,10000)).await;
                if generation.get()!=g{return;}
                match result{
                    Ok(data)=>{replace(&list,data.iter().map(|p|format!("{}{} · {}{}",if p.entry.favorite{"★ "}else{""},p.entry.item.title,p.entry.item.kind,if p.entry.position>0&&!p.entry.watched{format!(" · resume {}s",p.entry.position)}else if p.entry.watched{" ✓".into()}else{String::new()})));status.set_text(&format!("{} titles",data.len()));rows.replace(data);}
                    Err(e)=>status.set_text(&e),
                }
            });
        }
    });
    for (label,v) in [("Recently watched",PersonalView::Recent),("Continue watching",PersonalView::Resume),("Continue series",PersonalView::ContinueSeries),("Recently tuned",PersonalView::LiveHistory),("Favorites",PersonalView::Favorites),("Portal favorites",PersonalView::PortalFavorites)]{
        let (view,refresh)=(view.clone(),refresh.clone());button(&bar,label,move||{view.set(v);refresh();});
    }
    let actions=gtk::Box::new(gtk::Orientation::Horizontal,6);area.append(&actions);
    {
        let (rows,list,view,weak,status,catalog,store,portal,player,series)=(rows.clone(),list.clone(),view.clone(),d.downgrade(),status.clone(),catalog.clone(),store.clone(),portal.clone(),player.clone(),series.clone());
        button(&actions,"Play / Continue",move||{
            let Some(item)=selected(&list,&rows) else{return;};
            if catalog.profile()!=Some(profile){return;}
            let (weak,status,catalog,store,portal,player,series)=(weak.clone(),status.clone(),catalog.clone(),store.clone(),portal.clone(),player.clone(),series.clone());
            let v=view.get();
            glib::MainContext::default().spawn_local(async move{
                let Some(d)=weak.upgrade() else{return;};
                if item.entry.item.kind=="series" {
                    let raw:serde_json::Value=serde_json::from_str(&item.entry.item.raw).unwrap_or_default();
                    let movie=video_id(&raw).unwrap_or(item.entry.item.id);
                    if matches!(v,PersonalView::ContinueSeries){
                        let (reply,response)=oneshot::channel();
                        if portal.send(Command::SyncSeries(profile,movie.clone(),reply)).is_ok(){let _=response.await;}
                        let result=store.run(move|db|db.next_episode(profile,&movie)).await;
                        if catalog.profile()!=Some(profile)||!d.is_visible(){return;}
                        match result{Ok(Some(next))=>{if let Some(player)=&player{series.close();player.play(profile,next.into());d.close();}},Ok(None)=>status.set_text("No known unwatched episodes."),Err(e)=>status.set_text(&e)}
                    }else{series.open(profile,movie,item.entry.item.title);d.close();}
                }else if let Some(player)=&player{series.close();player.play(profile,item.into());d.close();}
            });
        });
    }
    for (label,mode) in [("Toggle favorite",0),("Mark watched",1),("Mark unwatched",2)]{
        let (rows,list,store,status,refresh)=(rows.clone(),list.clone(),store.clone(),status.clone(),refresh.clone());
        button(&actions,label,move||{
            let Some(p)=selected(&list,&rows) else{return;};
            let (store,status,refresh)=(store.clone(),status.clone(),refresh.clone());
            glib::MainContext::default().spawn_local(async move{
                let e=p.entry;
                let result=store.run(move|db|match mode{
                    0=>db.favorite(profile,&e.item.kind,&e.item.id,!e.favorite),
                    _ if e.item.kind=="series"=>{
                        let raw:serde_json::Value=serde_json::from_str(&e.item.raw).unwrap_or_default();
                        let id=video_id(&raw).unwrap_or(e.item.id);
                        db.mark_series(profile,&id,None,None,mode==1).map(|_|())
                    }
                    _ if e.item.kind!="live"=>db.mark(profile,&e.item.kind,&e.item.id,mode==1),
                    _=>Ok(())
                }).await;
                match result{Ok(())=>refresh(),Err(e)=>status.set_text(&e)}
            });
        });
    }
    {let refresh=refresh.clone();button(&actions,"Refresh",move||refresh());}
    let collection_name=gtk::Entry::builder().placeholder_text("Collection name").build();
    let add_row=gtk::Box::new(gtk::Orientation::Horizontal,6);area.append(&add_row);add_row.append(&collection_name);
    {
        let (list,rows,store,status)=(list.clone(),rows.clone(),store.clone(),status.clone());
        button(&add_row,"Add selected to collection",move||{
            let name=collection_name.text().trim().to_owned();
            let Some(p)=selected(&list,&rows)else{return;};
            if name.is_empty(){status.set_text("Enter a collection name.");return;}
            let (store,status)=(store.clone(),status.clone());
            glib::MainContext::default().spawn_local(async move{
                let result=store.run(move|db|{
                    let id=db.collection(profile,&name)?;
                    db.set_collection_member(profile,id,&p.entry.item.kind,&p.entry.item.id,true)
                }).await;
                match result{Ok(())=>status.set_text("Added to collection."),Err(e)=>status.set_text(&e)}
            });
        });
    }
    refresh();d.present();
}

fn collections(parent:&gtk::ApplicationWindow,catalog:Rc<Catalog>,store:Store,player:Option<Rc<Player>>,series:Rc<SeriesBrowser>){
    let Some(profile)=catalog.profile() else{return;};
    let catalog_entry=catalog.selected_entry();
    let d=dialog(parent,"Collections");
    let area=d.content_area();
    let name=gtk::Entry::builder().placeholder_text("Collection name").build();area.append(&name);
    let status=gtk::Label::new(None);area.append(&status);
    let lists=gtk::Box::new(gtk::Orientation::Horizontal,8);area.append(&lists);
    let left=gtk::Box::new(gtk::Orientation::Vertical,4);left.set_hexpand(true);lists.append(&left);
    let right=gtk::Box::new(gtk::Orientation::Vertical,4);right.set_hexpand(true);lists.append(&right);
    let collections=list(&left);let members=list(&right);
    let names=Rc::new(RefCell::new(Vec::<Named>::new()));let items=Rc::new(RefCell::new(Vec::<PersonalItem>::new()));
    let refresh_members:Rc<dyn Fn()>=Rc::new({
        let (store,collections,names,members,items,status)=(store.clone(),collections.clone(),names.clone(),members.clone(),items.clone(),status.clone());
        let generation=Rc::new(Cell::new(0u64));
        move||{
            let g=generation.get()+1;generation.set(g);
            let Some(c)=selected(&collections,&names)else{replace(&members,std::iter::empty());items.borrow_mut().clear();return;};
            items.borrow_mut().clear();replace(&members,std::iter::empty());
            let (store,members,items,status,generation)=(store.clone(),members.clone(),items.clone(),status.clone(),generation.clone());
            glib::MainContext::default().spawn_local(async move{
                let result=store.run(move|db|db.personal_items(profile,PersonalView::Collection(c.id),10000)).await;
                if generation.get()!=g{return;}
                match result{Ok(data)=>{replace(&members,data.iter().map(|p|p.entry.item.title.clone()));items.replace(data);},Err(e)=>status.set_text(&e)}
            });
        }
    });
    {let refresh=refresh_members.clone();collections.connect_row_selected(move|_,_|refresh());}
    let refresh:Rc<dyn Fn()>=Rc::new({
        let (store,collections,names,status,refresh_members)=(store.clone(),collections.clone(),names.clone(),status.clone(),refresh_members.clone());
        move||{
            let (store,collections,names,status,refresh_members)=(store.clone(),collections.clone(),names.clone(),status.clone(),refresh_members.clone());
            glib::MainContext::default().spawn_local(async move{
                match store.run(move|db|db.collections(profile)).await{
                    Ok(data)=>{
                        let previous=selected(&collections,&names).map(|c|c.id);
                        replace(&collections,data.iter().map(|c|c.name.clone()));
                        let index=data.iter().position(|c|Some(c.id)==previous).unwrap_or(0);
                        names.replace(data);
                        collections.select_row(collections.row_at_index(index as i32).as_ref());
                        refresh_members();
                    }
                    Err(e)=>status.set_text(&e)
                }
            });
        }
    });
    let actions=gtk::Box::new(gtk::Orientation::Horizontal,4);area.append(&actions);
    for (label,mode) in [("Create",0),("Rename",1),("Delete",2),("Add catalog selection",3),("Remove member",4),("Move up",5),("Move down",6)]{
        let (store,collections,members,names,items,name,status,refresh,refresh_members,catalog_entry)=(store.clone(),collections.clone(),members.clone(),names.clone(),items.clone(),name.clone(),status.clone(),refresh.clone(),refresh_members.clone(),catalog_entry.clone());
        button(&actions,label,move||{
            let typed=name.text().trim().to_owned();
            if mode<=1&&typed.is_empty(){status.set_text("Enter a collection name.");return;}
            let c=selected(&collections,&names);
            if mode!=0&&c.is_none(){return;}
            let member=selected(&members,&items);
            let (store,status,refresh,refresh_members,catalog_entry)=(store.clone(),status.clone(),refresh.clone(),refresh_members.clone(),catalog_entry.clone());
            glib::MainContext::default().spawn_local(async move{
                let result=store.run(move|db|{
                    if mode==0{return db.collection(profile,&typed).map(|_|());}
                    let id=c.unwrap().id;
                    match mode{
                        1=>db.rename_collection(profile,id,&typed),
                        2=>db.delete_collection(profile,id),
                        3=>if let Some(e)=catalog_entry{db.set_collection_member(profile,id,&e.item.kind,&e.item.id,true)}else{Ok(())},
                        4=>if let Some(p)=member{db.set_collection_member(profile,id,&p.entry.item.kind,&p.entry.item.id,false)}else{Ok(())},
                        5|6=>if let Some(p)=member{db.move_collection_item(profile,id,&p.entry.item.kind,&p.entry.item.id,mode==5)}else{Ok(())},
                        _=>Ok(())
                    }
                }).await;
                match result{Ok(())=>{if mode<=2{refresh();}else{refresh_members();}},Err(e)=>status.set_text(&e)}
            });
        });
    }
    {
        let (members,items,weak)=(members.clone(),items.clone(),d.downgrade());
        button(&actions,"Play / Browse member",move||{
            let Some(item)=selected(&members,&items)else{return;};
            if catalog.profile()!=Some(profile){return;}
            if item.entry.item.kind=="series" {
                let raw:serde_json::Value=serde_json::from_str(&item.entry.item.raw).unwrap_or_default();
                let movie=video_id(&raw).unwrap_or(item.entry.item.id);
                series.open(profile,movie,item.entry.item.title);
            }else if let Some(player)=&player{
                series.close();player.play(profile,item.into());
            }
            if let Some(d)=weak.upgrade(){d.close();}
        });
    }
    refresh();d.present();
}
