use rusqlite::{params,Connection,Result};
use std::path::Path;
pub struct Library { db: Connection }
#[derive(Clone,Debug)]
pub struct Item { pub id:String,pub kind:String,pub parent:Option<String>,pub title:String,pub raw:String,pub added:Option<i64> }
#[derive(Clone,Debug)]
pub struct Entry { pub item:Item,pub favorite:bool,pub watched:bool,pub position:i64 }
#[derive(Clone,Copy)]
pub enum Sort { Name, NameDescending, Added, Watched }
impl Library {
    pub fn open(path:impl AsRef<Path>)->Result<Self>{Self::init(Connection::open(path)?)}
    pub fn memory()->Result<Self>{Self::init(Connection::open_in_memory()?)}
    fn init(db:Connection)->Result<Self>{
        db.execute_batch(include_str!("../schema.sql"))?;
        Ok(Self{db})
    }
    pub fn profile(&self,account:&str,name:&str)->Result<i64>{
        self.db.execute("INSERT OR IGNORE INTO profiles(account,name) VALUES(?1,?2)",params![account,name])?;
        self.db.query_row("SELECT id FROM profiles WHERE account=?1 AND name=?2",params![account,name],|r|r.get(0))
    }
    pub fn category(&self,account:&str,kind:&str,id:&str,name:&str)->Result<()>{
        self.db.execute("INSERT INTO categories VALUES(?1,?2,?3,?4) ON CONFLICT(account,kind,id) DO UPDATE SET name=excluded.name",params![account,kind,id,name])?;Ok(())
    }
    pub fn merge_category(&mut self,account:&str,kind:&str,category:&str,items:&[Item],complete:bool)->Result<()>{
        let tx=self.db.transaction()?;
        if complete {tx.execute("DELETE FROM membership WHERE account=?1 AND kind=?2 AND category=?3",params![account,kind,category])?;}
        for i in items {
            if i.kind!=kind {return Err(rusqlite::Error::InvalidQuery);}
            tx.execute("INSERT INTO media(account,kind,id,parent,title,raw,added) VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(account,kind,id) DO UPDATE SET parent=excluded.parent,title=excluded.title,raw=excluded.raw,added=COALESCE(excluded.added,media.added)",params![account,i.kind,i.id,i.parent,i.title,i.raw,i.added])?;
            tx.execute("INSERT OR IGNORE INTO membership VALUES(?1,?2,?3,?4)",params![account,kind,i.id,category])?;
        }
        tx.execute("INSERT INTO sync_state VALUES(?1,?2,?3,?4,unixepoch()) ON CONFLICT(account,kind,category) DO UPDATE SET complete=excluded.complete,updated=excluded.updated",params![account,kind,category,complete])?;
        tx.commit()
    }
    pub fn exclude(&self,profile:i64,kind:&str,category:&str,hide:bool)->Result<()>{
        if hide {self.db.execute("INSERT OR IGNORE INTO exclusions VALUES(?1,?2,?3)",params![profile,kind,category])?;}else{self.db.execute("DELETE FROM exclusions WHERE profile=?1 AND kind=?2 AND category=?3",params![profile,kind,category])?;}Ok(())
    }
    pub fn favorite(&self,profile:i64,kind:&str,id:&str,value:bool)->Result<()>{
        if value{self.db.execute("INSERT OR IGNORE INTO favorites VALUES(?1,?2,?3)",params![profile,kind,id])?;}else{self.db.execute("DELETE FROM favorites WHERE profile=?1 AND kind=?2 AND id=?3",params![profile,kind,id])?;}Ok(())
    }
    pub fn progress(&self,profile:i64,kind:&str,id:&str,position:i64,duration:i64,finished:bool)->Result<()>{
        let position=position.max(0);let duration=duration.max(0);
        let watched=finished || (duration>0 && position as f64/duration as f64>=0.9);
        self.db.execute("INSERT INTO watch VALUES(?1,?2,?3,?4,?5,?6,unixepoch()) ON CONFLICT(profile,kind,id) DO UPDATE SET position=excluded.position,duration=excluded.duration,watched=MAX(watch.watched,excluded.watched),last_played=excluded.last_played",params![profile,kind,id,position,duration,watched])?;Ok(())
    }
    pub fn mark(&self,profile:i64,kind:&str,id:&str,watched:bool)->Result<()>{
        self.db.execute("INSERT INTO watch(profile,kind,id,position,duration,watched) VALUES(?1,?2,?3,0,0,?4) ON CONFLICT(profile,kind,id) DO UPDATE SET watched=excluded.watched,position=CASE WHEN excluded.watched=0 THEN 0 ELSE watch.position END",params![profile,kind,id,watched])?;Ok(())
    }
    pub fn collection(&self,profile:i64,name:&str)->Result<i64>{
        self.db.execute("INSERT OR IGNORE INTO collections(profile,name) VALUES(?1,?2)",params![profile,name])?;
        self.db.query_row("SELECT id FROM collections WHERE profile=?1 AND name=?2",params![profile,name],|r|r.get(0))
    }
    pub fn collect(&self,collection:i64,kind:&str,id:&str,add:bool)->Result<()>{
        if add {self.db.execute("INSERT OR IGNORE INTO collection_items VALUES(?1,?2,?3)",params![collection,kind,id])?;}else{self.db.execute("DELETE FROM collection_items WHERE collection=?1 AND kind=?2 AND id=?3",params![collection,kind,id])?;}Ok(())
    }
    pub fn query(&self,profile:i64,kind:&str,category:Option<&str>,filter:&str,sort:Sort,limit:u32,offset:u32)->Result<Vec<Entry>>{
        let order=match sort{Sort::Name=>"m.title COLLATE NOCASE",Sort::NameDescending=>"m.title COLLATE NOCASE DESC",Sort::Added=>"COALESCE(m.added,m.first_seen) DESC",Sort::Watched=>"w.last_played DESC"};
        let sql=format!("SELECT m.id,m.kind,m.parent,m.title,m.raw,m.added,f.id IS NOT NULL,COALESCE(w.watched,0),COALESCE(w.position,0) FROM media m JOIN profiles p ON p.account=m.account AND p.id=?1 LEFT JOIN favorites f ON f.profile=p.id AND f.kind=m.kind AND f.id=m.id LEFT JOIN watch w ON w.profile=p.id AND w.kind=m.kind AND w.id=m.id WHERE m.kind=?2 AND instr(lower(m.title),lower(?4))>0 AND EXISTS(SELECT 1 FROM membership c WHERE c.account=m.account AND c.kind=m.kind AND c.id=m.id AND (?3 IS NULL OR c.category=?3) AND NOT EXISTS(SELECT 1 FROM exclusions e WHERE e.profile=p.id AND e.kind=c.kind AND e.category=c.category)) ORDER BY (f.id IS NOT NULL) DESC,{order},m.id LIMIT ?5 OFFSET ?6");
        let mut stmt=self.db.prepare(&sql)?;
        let rows=stmt.query_map(params![profile,kind,category,filter,limit,offset],|r|Ok(Entry{item:Item{id:r.get(0)?,kind:r.get(1)?,parent:r.get(2)?,title:r.get(3)?,raw:r.get(4)?,added:r.get(5)?},favorite:r.get(6)?,watched:r.get(7)?,position:r.get(8)?}))?;
        rows.collect()
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn visibility_and_profiles(){
        let mut l=Library::memory().unwrap();
        let a=l.profile("account","A").unwrap();let b=l.profile("account","B").unwrap();
        for c in ["one","two"]{l.category("account","movie",c,c).unwrap();}
        let item=Item{id:"1".into(),kind:"movie".into(),parent:None,title:"Example".into(),raw:"{}".into(),added:None};
        for c in ["one","two"]{l.merge_category("account","movie",c,std::slice::from_ref(&item),true).unwrap();}
        l.exclude(a,"movie","one",true).unwrap();
        l.favorite(a,"movie","1",true).unwrap();
        l.progress(a,"movie","1",91,100,false).unwrap();
        let q=|l:&Library,p|l.query(p,"movie",None,"exa",Sort::Name,100,0).unwrap();
        assert_eq!(q(&l,a).len(),1);assert!(q(&l,a)[0].watched);assert!(q(&l,a)[0].favorite);
        assert!(!q(&l,b)[0].watched);assert!(!q(&l,b)[0].favorite);
        l.exclude(a,"movie","two",true).unwrap();assert!(q(&l,a).is_empty());
        l.merge_category("account","movie","two",&[],false).unwrap();assert_eq!(q(&l,b).len(),1);
    }
}
