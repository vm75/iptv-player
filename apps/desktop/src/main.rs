use gtk::{gio,glib,prelude::*};
use gst::prelude::*;
use iptv_providers::stalker::{Config,Device,Kind,Stalker,field,Playback};
use iptv_library::{Library,Item,Sort,Entry};
use serde_json::Value;
use std::{cell::RefCell,rc::Rc,sync::mpsc,time::Duration};
enum Command {
    Connect(Config), Sync(Kind), Play(Entry), Details(Entry), Finish(Playback,Option<u64>),
}
enum Event {
    Connected, Catalog(Kind,Vec<(String,String,Vec<Item>)>), Playing(Entry,Playback), Details(String), Error(String),
}
fn kind_name(k:Kind)->&'static str {match k{Kind::Live=>"live",Kind::Movie=>"movie",Kind::Series=>"series"}}
fn worker(mut rx:tokio::sync::mpsc::UnboundedReceiver<Command>, tx:mpsc::Sender<Event>){
    let rt=tokio::runtime::Runtime::new().expect("runtime");
    rt.block_on(async move{
        let mut portal:Option<Stalker>=None;
        while let Some(cmd)=rx.recv().await{
            let result:Result<Event,String>=async{
                match cmd{
                    Command::Connect(config)=>{
                        let mut p=Stalker::new(config).map_err(|e|e.to_string())?;
                        p.authenticate().await.map_err(|e|e.to_string())?;
                        portal=Some(p);Ok(Event::Connected)
                    }
                    Command::Sync(kind)=>{
                        let p=portal.as_mut().ok_or("Connect first")?;
                        let categories=p.categories(kind).await.map_err(|e|e.to_string())?;
                        let mut result=Vec::new();
                        for c in categories{
                            let Some(id)=field(&c,&["id","category_id"]) else{continue};
                            let name=field(&c,&["title","name","category_name"]).unwrap_or_else(||id.clone());
                            let mut items=Vec::new();let mut page=1;
                            loop{
                                let data=p.catalog_page(kind,&id,page).await.map_err(|e|e.to_string())?;
                                let pages=data.total_pages();
                                if pages>10000 || (data.rows.is_empty()&&page<pages){return Err("Incomplete catalog page".into());}
                                for row in data.rows{
                                    if let (Some(mid),Some(title))=(field(&row,&["id","movie_id","channel_id","video_id"]),field(&row,&["name","title"])){
                                        items.push(Item{id:mid,kind:kind_name(kind).into(),parent:None,title,raw:row.to_string(),added:field(&row,&["added","added_at"]).and_then(|s|s.parse().ok())});
                                    }
                                }
                                if page>=pages{break;}page+=1;
                            }
                            result.push((id,name,items));
                        }
                        Ok(Event::Catalog(kind,result))
                    }
                    Command::Play(entry)=>{
                        let p=portal.as_mut().ok_or("Connect first")?;
                        let raw:Value=serde_json::from_str(&entry.item.raw).map_err(|_|"Invalid item")?;
                        let link=if entry.item.kind=="live"{
                            p.resolve_channel(&entry.item.id,raw["cmd"].as_str().ok_or("Missing channel command")?).await
                        }else if entry.item.kind=="movie"{
                            p.resolve_video(&entry.item.id,None,None,None).await
                        }else{return Err("Series navigation is not implemented yet".into());}.map_err(|e|e.to_string())?;
                        Ok(Event::Playing(entry,link))
                    }
                    Command::Details(entry)=>{
                        let p=portal.as_mut().ok_or("Connect first")?;
                        let raw:Value=serde_json::from_str(&entry.item.raw).map_err(|_|"Invalid item")?;
                        let data=if entry.item.kind=="movie"{p.movie_details(&entry.item.id).await.map_err(|e|e.to_string())?}else{raw};
                        let text=["name","title","description","plot","year","director","actors"].iter().filter_map(|key|field(&data,&[*key]).map(|v|format!("{key}: {v}"))).collect::<Vec<_>>().join("\n");
                        Ok(Event::Details(text))
                    }
                    Command::Finish(link,pos)=>{p_finish(&mut portal,&link,pos).await?;Ok(Event::Details("Playback stopped".into()))}
                }
            }.await;
            let _=tx.send(result.unwrap_or_else(Event::Error));
        }
    });
}
async fn p_finish(p:&mut Option<Stalker>,link:&Playback,pos:Option<u64>)->Result<(),String>{
    p.as_mut().ok_or("Not connected")?.finish_playback(link,pos).await.map_err(|e|e.to_string())
}
struct State{
    library:Library, account:String,profile:Option<i64>,kind:Kind,category:Option<String>,categories:Vec<(String,String)>,entries:Vec<Entry>,active:Option<(Entry,Playback)>,sort:Sort,
}
fn refresh(s:&Rc<RefCell<State>>, list:&gtk::ListBox, filter:&gtk::SearchEntry,status:&gtk::Label){
    while let Some(child)=list.first_child(){list.remove(&child);}
    let mut s=s.borrow_mut();let Some(p)=s.profile else{return;};
    match s.library.query(p,kind_name(s.kind),s.category.as_deref(),filter.text().as_str(),s.sort,10000,0){
        Ok(rows)=>{
            for row in &rows{
                let text=format!("{}{}{}",if row.favorite{"★ "}else{""},row.item.title,if row.watched{" ✓"}else{""});
                let label=gtk::Label::new(Some(&text));label.set_xalign(0.0);label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                list.append(&label);
            }
            status.set_text(&format!("{} titles (up to 10,000 shown)",rows.len()));s.entries=rows;
        }
        Err(e)=>status.set_text(&format!("Catalog error: {e}")),
    }
}
fn main(){
    gst::init().expect("GStreamer initialization");
    let app=gtk::Application::builder().application_id("org.iptvplayer.desktop").build();
    app.connect_activate(build);app.run();
}
fn build(app:&gtk::Application){
    let path=glib::user_data_dir().join("iptv-player");if std::fs::create_dir_all(&path).is_err(){eprintln!("Cannot create application data directory");return;}
    let library=match Library::open(path.join("library.sqlite")){Ok(l)=>l,Err(e)=>{eprintln!("Database error: {e}");return;}};
    let state=Rc::new(RefCell::new(State{library,account:String::new(),profile:None,kind:Kind::Live,category:None,categories:vec![],entries:vec![],active:None,sort:Sort::Name}));
    let (cmd,rx)=tokio::sync::mpsc::unbounded_channel();let (tx,events)=mpsc::channel();std::thread::spawn(move||worker(rx,tx));
    let window=gtk::ApplicationWindow::builder().application(app).title("IPTV Player").default_width(1200).default_height(760).build();
    let root=gtk::Box::new(gtk::Orientation::Vertical,8);root.set_margin_top(10);root.set_margin_bottom(10);root.set_margin_start(10);root.set_margin_end(10);
    let setup=gtk::Grid::builder().column_spacing(8).row_spacing(6).build();
    let fields=[("Endpoint","https://portal.example/stalker_portal/server/load.php"),("MAC","Registered MAC"),("Serial","Serial"),("Device ID","Device ID"),("Device ID 2","Device ID 2"),("Signature","MAG520 signature"),("Prehash","MAG520 prehash"),("HW version 2","MAG520 hardware hash"),("ADID","Optional ADID"),("Profile","Default")];
    let entries:Vec<gtk::Entry>=fields.iter().enumerate().map(|(i,(name,hint))|{
        let entry=gtk::Entry::builder().placeholder_text(*hint).hexpand(true).build();if i==9{entry.set_text("Default");} if (1..=8).contains(&i){entry.set_visibility(false);}
        let col=(i%2) as i32*2;let row=(i/2) as i32;setup.attach(&gtk::Label::new(Some(name)),col,row,1,1);setup.attach(&entry,col+1,row,1,1);entry
    }).collect();
    let mag=gtk::CheckButton::with_label("MAG520 / STBEmu");let connect=gtk::Button::with_label("Connect");
    setup.attach(&mag,0,5,2,1);setup.attach(&connect,2,5,2,1);root.append(&setup);
    let toolbar=gtk::Box::new(gtk::Orientation::Horizontal,6);
    let kinds=gtk::DropDown::from_strings(&["Live TV","Movies","Series"]);let categories=gtk::ComboBoxText::new();categories.append(Some(""),"Everything");categories.set_active_id(Some(""));
    let filter=gtk::SearchEntry::builder().placeholder_text("Quick filter").hexpand(true).build();
    let sort=gtk::DropDown::from_strings(&["Name A–Z","Name Z–A","Recently added","Recently watched"]);
    let sync=gtk::Button::with_label("Refresh catalog");let exclude=gtk::Button::with_label("Hide category");
    for w in [kinds.clone().upcast::<gtk::Widget>(),categories.clone().upcast(),filter.clone().upcast(),sort.clone().upcast(),sync.clone().upcast(),exclude.clone().upcast()]{toolbar.append(&w);}
    root.append(&toolbar);
    let split=gtk::Paned::new(gtk::Orientation::Horizontal);split.set_vexpand(true);split.set_position(360);
    let list=gtk::ListBox::new();let scroller=gtk::ScrolledWindow::builder().child(&list).vexpand(true).build();split.set_start_child(Some(&scroller));
    let right=gtk::Box::new(gtk::Orientation::Vertical,8);
    let picture=gtk::Picture::new();picture.set_vexpand(true);picture.set_can_shrink(true);right.append(&picture);
    let controls=gtk::Box::new(gtk::Orientation::Horizontal,6);
    let play=gtk::Button::with_label("Play / resume");let pause=gtk::Button::with_label("Pause");let stop=gtk::Button::with_label("Stop");let favorite=gtk::Button::with_label("Favorite");let watched=gtk::Button::with_label("Watched");let details=gtk::Button::with_label("Details");
    for b in [&play,&pause,&stop,&favorite,&watched,&details]{controls.append(b);}right.append(&controls);
    let info=gtk::Label::new(None);info.set_wrap(true);info.set_xalign(0.0);right.append(&info);
    split.set_end_child(Some(&right));root.append(&split);let status=gtk::Label::new(Some("Connect to an authorized portal."));status.set_xalign(0.0);root.append(&status);window.set_child(Some(&root));
    let player=match gst::ElementFactory::make("playbin").build(){Ok(p)=>p,Err(_)=>{status.set_text("GStreamer playbin is missing");window.present();return;}};
    let sink=match gst::ElementFactory::make("gtk4paintablesink").build(){Ok(s)=>s,Err(_)=>{status.set_text("Install GStreamer gtk4paintablesink plugin");window.present();return;}};
    let paintable=sink.property::<gtk::gdk::Paintable>("paintable");picture.set_paintable(Some(&paintable));player.set_property("video-sink",&sink);
    {let state=state.clone();let cmd=cmd.clone();let status=status.clone();connect.connect_clicked(move |_|{
        let val=|i:usize|entries[i].text().to_string();
        let endpoint=match url::Url::parse(&val(0)){Ok(u)=>u,Err(_)=>{status.set_text("Invalid endpoint");return;}};
        let device=if mag.is_active(){Device::Mag520{signature:val(5),prehash:val(6),hw_version_2:val(7),adid:val(8)}}else{Device::Generic};
        let account=format!("{}|{}",endpoint,val(1));let mut s=state.borrow_mut();
        match s.library.profile(&account,&val(9)){Ok(p)=>{s.account=account;s.profile=Some(p);},Err(e)=>{status.set_text(&e.to_string());return;}}
        let config=Config{endpoint,mac:val(1),serial:val(2),device_id:val(3),device_id2:val(4),timezone:"Europe/Paris".into(),user_agent:"Mozilla/5.0 (QtEmbedded; U; Linux; C) AppleWebKit/533.3 (KHTML, like Gecko) MAG200 stbapp ver: 2 rev: 250 Safari/533.3".into(),device};
        status.set_text("Connecting…");let _=cmd.send(Command::Connect(config));
    });}
    {let state=state.clone();let cmd=cmd.clone();let status=status.clone();sync.connect_clicked(move |_|{status.set_text("Synchronizing catalog…");let _=cmd.send(Command::Sync(state.borrow().kind));});}
    {let state=state.clone();let cmd=cmd.clone();let categories=categories.clone();let list=list.clone();let filter=filter.clone();let status=status.clone();kinds.connect_selected_notify(move |k|{
        {let mut s=state.borrow_mut();s.kind=match k.selected(){0=>Kind::Live,1=>Kind::Movie,_=>Kind::Series};s.category=None;}
        categories.remove_all();categories.append(Some(""),"Everything");categories.set_active_id(Some(""));
        refresh(&state,&list,&filter,&status);let _=cmd.send(Command::Sync(state.borrow().kind));
    });}
    {let state=state.clone();let list=list.clone();let filter=filter.clone();let status=status.clone();categories.connect_changed(move |c|{
        state.borrow_mut().category=c.active_id().filter(|s|!s.is_empty()).map(|s|s.to_string());refresh(&state,&list,&filter,&status);
    });}
    {let state=state.clone();let list=list.clone();let status=status.clone();filter.connect_search_changed(move |f|refresh(&state,&list,f,&status));}
    {let state=state.clone();let list=list.clone();let filter=filter.clone();let status=status.clone();sort.connect_selected_notify(move |d|{
        state.borrow_mut().sort=match d.selected(){1=>Sort::NameDescending,2=>Sort::Added,3=>Sort::Watched,_=>Sort::Name};refresh(&state,&list,&filter,&status);
    });}
    {let state=state.clone();let list=list.clone();let filter=filter.clone();let status=status.clone();exclude.connect_clicked(move |_|{
        {let s=state.borrow();if let (Some(p),Some(c))=(s.profile,s.category.as_deref()){let _=s.library.exclude(p,kind_name(s.kind),c,true);}}
        refresh(&state,&list,&filter,&status);
    });}
    for (button,mode) in [(&favorite,0),(&watched,1),(&details,2),(&play,3)]{
        let state=state.clone();let list=list.clone();let filter=filter.clone();let status=status.clone();let cmd=cmd.clone();
        button.connect_clicked(move |_|{
            let Some(row)=list.selected_row() else{return;};
            {let s=state.borrow();let Some(entry)=s.entries.get(row.index() as usize).cloned()else{return;};let Some(p)=s.profile else{return;};
            match mode{0=>{let _=s.library.favorite(p,&entry.item.kind,&entry.item.id,!entry.favorite);},1=>{let _=s.library.mark(p,&entry.item.kind,&entry.item.id,!entry.watched);},2=>{let _=cmd.send(Command::Details(entry));},_=>{let _=cmd.send(Command::Play(entry));}}}
            if mode<2{refresh(&state,&list,&filter,&status);}
        });
    }
    {let player=player.clone();pause.connect_clicked(move |_|{let next=if player.current_state()==gst::State::Playing{gst::State::Paused}else{gst::State::Playing};let _=player.set_state(next);});}
    {let player=player.clone();let state=state.clone();let cmd=cmd.clone();stop.connect_clicked(move |_|finish(&state,&player,&cmd,false));}
    {let player=player.clone();let state=state.clone();let cmd=cmd.clone();window.connect_close_request(move |_|{finish(&state,&player,&cmd,false);glib::Propagation::Proceed});}
    {let player=player.clone();let state=state.clone();let cmd=cmd.clone();let status=status.clone();let bus=player.bus().expect("bus");let guard=bus.add_watch_local(move |_,msg|{
        match msg.view(){gst::MessageView::Eos(..)=>finish(&state,&player,&cmd,true),gst::MessageView::Error(..)=>{status.set_text("Playback failed");finish(&state,&player,&cmd,false);},_=>{}}
        glib::ControlFlow::Continue
    }).expect("bus watch");std::mem::forget(guard);}
    {let state=state.clone();let player=player.clone();glib::timeout_add_local(Duration::from_secs(10),move ||{checkpoint(&state,&player,false);glib::ControlFlow::Continue});}
    {let state=state.clone();let player=player.clone();let cmd=cmd.clone();let status=status.clone();let list=list.clone();let filter=filter.clone();let categories=categories.clone();let info=info.clone();
    glib::timeout_add_local(Duration::from_millis(100),move ||{
        while let Ok(event)=events.try_recv(){match event{
            Event::Connected=>{status.set_text("Connected");let _=cmd.send(Command::Sync(state.borrow().kind));}
            Event::Error(e)=>status.set_text(&e),
            Event::Details(d)=>info.set_text(&d),
            Event::Catalog(kind,rows)=>{
                let visible={let mut s=state.borrow_mut();let account=s.account.clone();let mut names=Vec::new();for (id,name,items) in rows{
                    if let Err(e)=s.library.category(&account,kind_name(kind),&id,&name).and_then(|_|s.library.merge_category(&account,kind_name(kind),&id,&items,true)){status.set_text(&e.to_string());continue;}
                    names.push((id,name));
                }if s.kind==kind{s.categories=names;Some(s.categories.clone())}else{None}};
                if let Some(names)=visible{categories.remove_all();categories.append(Some(""),"Everything");for (id,name) in names{categories.append(Some(&id),&name);}categories.set_active_id(Some(""));refresh(&state,&list,&filter,&status);}
            }
            Event::Playing(entry,link)=>{
                finish(&state,&player,&cmd,false);player.set_property("uri",link.url.as_str());let _=player.set_state(gst::State::Playing);
                if entry.position>0&&!entry.watched{let p=player.clone();let pos=entry.position;glib::timeout_add_local_once(Duration::from_secs(2),move ||{let _=p.seek_simple(gst::SeekFlags::FLUSH|gst::SeekFlags::KEY_UNIT,gst::ClockTime::from_seconds(pos as u64));});}
                info.set_text(&entry.item.title);state.borrow_mut().active=Some((entry,link));
            }
        }}
        glib::ControlFlow::Continue
    });}
    window.present();
}
fn checkpoint(state:&Rc<RefCell<State>>,player:&gst::Element,finished:bool)->Option<u64>{
    let s=state.borrow();let (entry,_)=s.active.as_ref()?;let profile=s.profile?;
    let position=player.query_position::<gst::ClockTime>().map(|t|t.seconds()).unwrap_or(0);
    let duration=player.query_duration::<gst::ClockTime>().map(|t|t.seconds()).unwrap_or(0);
    let _=s.library.progress(profile,&entry.item.kind,&entry.item.id,position as i64,duration as i64,finished&&entry.item.kind!="live");Some(position)
}
fn finish(state:&Rc<RefCell<State>>,player:&gst::Element,cmd:&tokio::sync::mpsc::UnboundedSender<Command>,finished:bool){
    let pos=checkpoint(state,player,finished);let _=player.set_state(gst::State::Null);
    if let Some((_,link))=state.borrow_mut().active.take(){let _=cmd.send(Command::Finish(link,pos));}
}
