use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named { pub id:i64, pub name:String }
#[derive(Clone, Copy, Debug)]
pub enum PersonalView { Recent, Resume, LiveHistory, Favorites, PortalFavorites, ContinueSeries, Collection(i64) }
#[derive(Clone, Debug)]
pub struct PersonalItem {
    pub entry:Entry,
    pub episode:Option<(String,String,String,Option<String>)>,
    pub last_played:i64,
}
impl Library {
    pub fn profiles(&self,account:&str)->Result<Vec<Named>> {
        let mut s=self.db.prepare("SELECT id,name FROM profiles WHERE account=?1 ORDER BY name COLLATE NOCASE,id")?;
        let rows=s.query_map([account],|r|Ok(Named{id:r.get(0)?,name:r.get(1)?}))?;rows.collect()
    }
    pub fn rename_profile(&self,account:&str,id:i64,name:&str)->Result<()> {
        if name.trim().is_empty(){return Err(rusqlite::Error::InvalidQuery);}
        if self.db.execute("UPDATE profiles SET name=?3 WHERE account=?1 AND id=?2",params![account,id,name.trim()])?!=1{return Err(rusqlite::Error::InvalidQuery);}Ok(())
    }
    /// Delete only the specified inactive profile, not its shared catalog.
    pub fn delete_profile(&mut self,account:&str,id:i64,active:i64)->Result<()>{
        if id==active{return Err(rusqlite::Error::InvalidQuery);}
        let tx=self.db.transaction()?;
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM profiles WHERE account=?1 AND id=?2)",params![account,id],|r|r.get::<_,bool>(0))?{return Err(rusqlite::Error::InvalidQuery);}
        tx.execute("DELETE FROM collection_items WHERE collection IN(SELECT id FROM collections WHERE profile=?1)",[id])?;
        for table in ["collections","watch_sessions","watch","favorites","exclusions","profile_preferences"] {
            tx.execute(&format!("DELETE FROM {table} WHERE profile=?1"),[id])?;
        }
        tx.execute("DELETE FROM profiles WHERE id=?1",[id])?;
        tx.commit()
    }
    pub fn preference(&self,profile:i64,key:&str)->Result<Option<String>> {
        self.db.query_row("SELECT value FROM profile_preferences WHERE profile=?1 AND key=?2",params![profile,key],|r|r.get(0)).optional()
    }
    pub fn set_preference(&self,profile:i64,key:&str,value:&str)->Result<()> {
        self.db.execute("INSERT INTO profile_preferences VALUES(?1,?2,?3) ON CONFLICT(profile,key) DO UPDATE SET value=excluded.value",params![profile,key,value])?;Ok(())
    }
    pub fn begin_session(&self,profile:i64,kind:&str,id:&str,title:&str)->Result<i64>{
        if !matches!(kind,"live"|"movie"|"episode"){return Err(rusqlite::Error::InvalidQuery);}
        self.db.execute("INSERT INTO watch_sessions(profile,kind,media_id,title) VALUES(?1,?2,?3,?4)",params![profile,kind,id,title])?;
        Ok(self.db.last_insert_rowid())
    }
    /// played is actual accumulated playing time, not the media seek position.
    pub fn checkpoint_session(&mut self,session:i64,position:i64,duration:i64,played:i64,finished:bool,end:bool)->Result<()> {
        let tx=self.db.transaction()?;
        let row:Option<(i64,String,String)>=tx.query_row("SELECT profile,kind,media_id FROM watch_sessions WHERE id=?1 AND ended IS NULL",[session],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
        let Some((profile,kind,id))=row else{return Ok(());};
        let (position,duration,played)=(position.max(0),duration.max(0),played.max(0));
        tx.execute("UPDATE watch_sessions SET position=?2,duration=?3,played=MAX(played,?4),finished=MAX(finished,?5),ended=CASE WHEN ?6 THEN unixepoch() ELSE NULL END WHERE id=?1",params![session,position,duration,played,finished,end])?;
        if kind!="live" && (played>0 || finished) {
            let watched=finished || (duration>0 && position as f64/duration as f64>=0.9);
            tx.execute("INSERT INTO watch VALUES(?1,?2,?3,?4,?5,?6,CASE WHEN ?7 THEN unixepoch() ELSE NULL END) ON CONFLICT(profile,kind,id) DO UPDATE SET position=excluded.position,duration=CASE WHEN excluded.duration>0 THEN excluded.duration ELSE watch.duration END,watched=MAX(watch.watched,excluded.watched),last_played=COALESCE(excluded.last_played,watch.last_played)",params![profile,kind,id,position,duration,watched,played>=30||finished])?;
        }
        tx.commit()
    }
    pub fn collections(&self,profile:i64)->Result<Vec<Named>>{
        let mut s=self.db.prepare("SELECT id,name FROM collections WHERE profile=?1 ORDER BY name COLLATE NOCASE,id")?;
        let rows=s.query_map([profile],|r|Ok(Named{id:r.get(0)?,name:r.get(1)?}))?;rows.collect()
    }
    pub fn rename_collection(&self,profile:i64,id:i64,name:&str)->Result<()> {
        if name.trim().is_empty(){return Err(rusqlite::Error::InvalidQuery);}
        if self.db.execute("UPDATE collections SET name=?3 WHERE profile=?1 AND id=?2",params![profile,id,name.trim()])?!=1{return Err(rusqlite::Error::InvalidQuery);}Ok(())
    }
    pub fn delete_collection(&mut self,profile:i64,id:i64)->Result<()> {
        let tx=self.db.transaction()?;
        tx.execute("DELETE FROM collection_items WHERE collection IN(SELECT id FROM collections WHERE profile=?1 AND id=?2)",params![profile,id])?;
        tx.execute("DELETE FROM collections WHERE profile=?1 AND id=?2",params![profile,id])?;tx.commit()
    }
    pub fn collection_member(&self,profile:i64,collection:i64,kind:&str,id:&str)->Result<bool>{
        self.db.query_row("SELECT EXISTS(SELECT 1 FROM collection_items i JOIN collections c ON c.id=i.collection WHERE c.profile=?1 AND c.id=?2 AND i.kind=?3 AND i.id=?4)",params![profile,collection,kind,id],|r|r.get(0))
    }
    pub fn set_collection_member(&self,profile:i64,collection:i64,kind:&str,id:&str,add:bool)->Result<()> {
        if !self.db.query_row("SELECT EXISTS(SELECT 1 FROM collections WHERE profile=?1 AND id=?2)",params![profile,collection],|r|r.get::<_,bool>(0))? {return Err(rusqlite::Error::InvalidQuery);}
        self.collect(collection,kind,id,add)
    }
    pub fn move_collection_item(&mut self,profile:i64,collection:i64,kind:&str,id:&str,up:bool)->Result<()> {
        let tx=self.db.transaction()?;
        let mut items={
            let mut s=tx.prepare("SELECT i.kind,i.id FROM collection_items i JOIN collections c ON c.id=i.collection WHERE c.profile=?1 AND c.id=?2 ORDER BY i.rank,i.kind,i.id")?;
            let rows=s.query_map(params![profile,collection],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?;rows.collect::<Result<Vec<_>>>()?
        };
        let index=items.iter().position(|(k,i)|k==kind&&i==id).ok_or(rusqlite::Error::InvalidQuery)?;
        let other=if up{index.checked_sub(1)}else{Some(index+1).filter(|i|*i<items.len())};
        if let Some(other)=other{items.swap(index,other);}
        for (rank,(k,i)) in items.iter().enumerate(){tx.execute("UPDATE collection_items SET rank=?4 WHERE collection=?1 AND kind=?2 AND id=?3",params![collection,k,i,rank as i64])?;}
        tx.commit()
    }
    pub fn replace_portal_favorites(&mut self,account:&str,ids:&[String])->Result<()> {
        let tx=self.db.transaction()?;tx.execute("DELETE FROM portal_favorites WHERE account=?1",[account])?;
        for id in ids{tx.execute("INSERT OR IGNORE INTO portal_favorites VALUES(?1,?2)",params![account,id])?;}tx.commit()
    }
    pub fn personal_items(&self,profile:i64,view:PersonalView,limit:u32)->Result<Vec<PersonalItem>>{
        // A visible parent series gives its episodes visibility. Match both catalog ID
        // and portal movie_id because some Stalker portals use different identifiers.
        let source="WITH visible AS (
          SELECT m.* FROM profiles p JOIN media m ON m.account=p.account WHERE p.id=?1 AND EXISTS(
            SELECT 1 FROM membership c WHERE c.account=m.account AND c.kind=m.kind AND c.id=m.id AND c.category!='*'
            AND NOT EXISTS(SELECT 1 FROM exclusions x WHERE x.profile=p.id AND x.kind=c.kind AND x.category=c.category))),
          items AS (
            SELECT account,kind,id,parent,title,raw,added,NULL AS series,NULL AS season,NULL AS episode,NULL AS number FROM visible
            UNION ALL
            SELECT e.account,'episode',i.watch_id,e.series,MIN(v.title)||' · '||e.title,'{}',NULL,e.series,e.season,e.id,n.number
            FROM visible v JOIN series_episodes e ON e.account=v.account AND (e.series=v.id OR e.series=CASE WHEN json_valid(v.raw) THEN CAST(json_extract(v.raw,'$.movie_id') AS TEXT) END)
            JOIN episode_identity i ON i.account=e.account AND i.series=e.series AND i.season=e.season AND i.id=e.id
            LEFT JOIN series_nodes n ON n.account=e.account AND n.series=e.series AND n.season=e.season AND n.id=e.id
            WHERE v.kind='series' OR (v.kind='movie' AND CASE WHEN json_valid(v.raw) THEN CAST(json_extract(v.raw,'$.is_series') AS TEXT)='1' ELSE 0 END)
            GROUP BY e.account,e.series,e.season,e.id,i.watch_id,e.title,n.number),
          recent AS (SELECT kind,media_id,MAX(started) AS last FROM watch_sessions WHERE profile=?1 AND (played>=30 OR finished=1) GROUP BY kind,media_id)
          SELECT m.id,m.kind,m.parent,m.title,m.raw,m.added,f.id IS NOT NULL,COALESCE(w.watched,0),COALESCE(w.position,0),m.series,m.season,m.episode,m.number,COALESCE(r.last,w.last_played,0)
          FROM items m LEFT JOIN watch w ON w.profile=?1 AND w.kind=m.kind AND w.id=m.id
          LEFT JOIN favorites f ON f.profile=?1 AND f.kind=m.kind AND f.id=m.id
          LEFT JOIN recent r ON r.kind=m.kind AND r.media_id=m.id";
        let (condition,order,collection)=match view{
            PersonalView::Recent=>("m.kind IN('movie','episode') AND (r.last IS NOT NULL OR w.last_played IS NOT NULL)","COALESCE(r.last,w.last_played,0) DESC",0),
            PersonalView::Resume=>("m.kind IN('movie','episode') AND w.position>0 AND w.watched=0","w.last_played DESC",0),
            PersonalView::LiveHistory=>("m.kind='live' AND r.last IS NOT NULL","r.last DESC",0),
            PersonalView::Favorites=>("f.id IS NOT NULL","m.title COLLATE NOCASE",0),
            PersonalView::PortalFavorites=>("m.kind='live' AND EXISTS(SELECT 1 FROM portal_favorites pf WHERE pf.account=m.account AND pf.id=m.id)","m.title COLLATE NOCASE",0),
            PersonalView::Collection(c)=>("EXISTS(SELECT 1 FROM collection_items ci JOIN collections co ON co.id=ci.collection WHERE co.profile=?1 AND co.id=?3 AND ci.kind=m.kind AND ci.id=m.id)","(SELECT rank FROM collection_items WHERE collection=?3 AND kind=m.kind AND id=m.id)",c),
            PersonalView::ContinueSeries=>("m.kind='series' AND EXISTS(SELECT 1 FROM episode_identity i JOIN watch ew ON ew.profile=?1 AND ew.kind='episode' AND ew.id=i.watch_id WHERE i.account=m.account AND (i.series=m.id OR i.series=CASE WHEN json_valid(m.raw) THEN CAST(json_extract(m.raw,'$.movie_id') AS TEXT) END) AND (ew.last_played IS NOT NULL OR ew.position>0 OR ew.watched=1)) AND (NOT EXISTS(SELECT 1 FROM series_coverage sc WHERE sc.account=m.account AND sc.series=COALESCE(CASE WHEN json_valid(m.raw) THEN NULLIF(CAST(json_extract(m.raw,'$.movie_id') AS TEXT),'0') END,m.id) AND sc.complete=1) OR EXISTS(SELECT 1 FROM episode_identity i LEFT JOIN watch ew ON ew.profile=?1 AND ew.kind='episode' AND ew.id=i.watch_id WHERE i.account=m.account AND i.series=COALESCE(CASE WHEN json_valid(m.raw) THEN NULLIF(CAST(json_extract(m.raw,'$.movie_id') AS TEXT),'0') END,m.id) AND COALESCE(ew.watched,0)=0))","m.title COLLATE NOCASE",0),
        };
        let sql=format!("{source} WHERE {condition} AND ?3>=0 ORDER BY {order},m.kind,m.id LIMIT ?2");
        let mut s=self.db.prepare(&sql)?;
        let rows=s.query_map(params![profile,limit,collection],|r|{
            let series:Option<String>=r.get(9)?;
            let episode=if let Some(series)=series{Some((series,r.get(10)?,r.get(11)?,r.get(12)?))}else{None};
            Ok(PersonalItem{entry:Entry{item:Item{id:r.get(0)?,kind:r.get(1)?,parent:r.get(2)?,title:r.get(3)?,raw:r.get(4)?,added:r.get(5)?},favorite:r.get(6)?,watched:r.get(7)?,position:r.get(8)?},episode,last_played:r.get(13)?})
        })?;rows.collect()
    }
    pub fn next_episode(&self,profile:i64,series:&str)->Result<Option<PersonalItem>>{
        let visible:bool=self.db.query_row("SELECT EXISTS(SELECT 1 FROM profiles p JOIN media m ON m.account=p.account WHERE p.id=?1 AND (m.kind='series' OR (m.kind='movie' AND CASE WHEN json_valid(m.raw) THEN CAST(json_extract(m.raw,'$.is_series') AS TEXT)='1' ELSE 0 END)) AND (m.id=?2 OR CASE WHEN json_valid(m.raw) THEN CAST(json_extract(m.raw,'$.movie_id') AS TEXT)=?2 ELSE 0 END) AND EXISTS(SELECT 1 FROM membership c WHERE c.account=m.account AND c.kind=m.kind AND c.id=m.id AND c.category!='*' AND NOT EXISTS(SELECT 1 FROM exclusions x WHERE x.profile=p.id AND x.kind=c.kind AND x.category=c.category)))",params![profile,series],|r|r.get(0))?;
        if !visible{return Ok(None);}
        let status=self.series_status(profile,series)?;
        let Some(e)=status.next_unwatched() else{return Ok(None);};
        let number=self.db.query_row("SELECT n.number FROM profiles p JOIN series_nodes n ON n.account=p.account WHERE p.id=?1 AND n.series=?2 AND n.season=?3 AND n.id=?4",params![profile,series,e.episode.season,e.episode.id],|r|r.get::<_,Option<String>>(0)).optional()?.flatten();
        Ok(Some(PersonalItem{entry:Entry{item:Item{id:e.episode.watch_id.clone(),kind:"episode".into(),parent:Some(series.into()),title:e.episode.title.clone(),raw:"{}".into(),added:None},favorite:false,watched:false,position:e.position},episode:Some((series.into(),e.episode.season.clone(),e.episode.id.clone(),number)),last_played:0}))
    }
}
