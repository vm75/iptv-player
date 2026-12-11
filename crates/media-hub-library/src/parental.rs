//! Server-scoped protection for adult live channels. Rules are independent of
//! profile exclusions and are evaluated before pagination or counts.
use super::*;

fn category_protected(alias:&str)->String {
    format!("COALESCE((SELECT o.protected FROM adult_overrides o WHERE o.account={alias}.account
        AND o.target='category' AND o.id={alias}.id),
        (lower({alias}.name) LIKE '%adult%' OR lower({alias}.name) LIKE '%xxx%'
         OR lower({alias}.name) LIKE '%18+%' OR lower({alias}.name) LIKE '%porn%'
         OR lower({alias}.name) LIKE '%erotic%'))")
}

fn item_protected()->String {
    let category=category_protected("ac");
    format!("COALESCE((SELECT o.protected FROM adult_overrides o WHERE o.account=m.account
        AND o.target='channel' AND o.id=m.id),
        ((CASE WHEN json_valid(m.raw) THEN
            COALESCE(CAST(json_extract(m.raw,'$.censored') AS TEXT) IN ('1','true'),0)
            OR COALESCE(CAST(json_extract(m.raw,'$.is_adult') AS TEXT) IN ('1','true'),0)
            OR COALESCE(CAST(json_extract(m.raw,'$.adult') AS TEXT) IN ('1','true'),0)
            ELSE 0 END)
         OR EXISTS(SELECT 1 FROM membership am JOIN categories ac
            ON ac.account=am.account AND ac.kind=am.kind AND ac.id=am.category
            WHERE am.account=m.account AND am.kind='live' AND am.id=m.id AND {category})))")
}

impl Library {
    /// Store closures are serialized. Never persist the request's session
    /// authorization as a profile exclusion or share it with another reader.
    pub fn with_parental_lock<T,E>(&mut self,locked:bool,read:impl FnOnce(&mut Self)->std::result::Result<T,E>)->std::result::Result<T,E>{
        let previous=std::mem::replace(&mut self.adult_locked,locked);
        let result=read(self);
        self.adult_locked=previous;
        result
    }
    pub(super) fn adult_item_visible_sql(&self)->String{
        if !self.adult_locked{return "1".into();}
        format!("(m.kind!='live' OR NOT ({}))",item_protected())
    }
    pub(super) fn adult_category_visible_sql(&self,alias:&str)->String{
        if !self.adult_locked{return "1".into();}
        format!("({alias}.kind!='live' OR NOT ({}))",category_protected(alias))
    }
    pub(super) fn adult_membership_visible_sql(&self,alias:&str)->String{
        if !self.adult_locked{return "1".into();}
        format!("({alias}.kind!='live' OR NOT EXISTS(SELECT 1 FROM categories ac
            WHERE ac.account={alias}.account AND ac.kind={alias}.kind AND ac.id={alias}.category AND {}))",category_protected("ac"))
    }
    pub fn parental_pin(&self)->Result<Option<String>>{
        self.db.query_row("SELECT hash FROM parental_pin WHERE singleton=1",[],|r|r.get(0)).optional()
    }
    pub fn set_parental_pin(&self,hash:&str)->Result<()>{
        self.db.execute("INSERT INTO parental_pin VALUES(1,?1) ON CONFLICT(singleton) DO UPDATE SET hash=excluded.hash",[hash])?;
        Ok(())
    }
    /// Unknown/deleted channels cannot authorize a saved recording while locked.
    pub fn adult_channel(&self,profile:i64,id:&str)->Result<bool>{
        let sql=format!("SELECT {} FROM profiles p JOIN media m ON m.account=p.account
            WHERE p.id=?1 AND m.kind='live' AND m.id=?2",item_protected());
        Ok(self.db.query_row(&sql,params![profile,id],|r|r.get::<_,bool>(0)).optional()?.unwrap_or(true))
    }
    pub fn set_adult_override(&self,profile:i64,target:&str,id:&str,protected:Option<bool>)->Result<bool>{
        let account=self.profile_account(profile)?;
        let table=match target {"category"=>"categories","channel"=>"media",_=>return Err(rusqlite::Error::InvalidQuery)};
        if !self.db.query_row(&format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE account=?1 AND kind='live' AND id=?2 AND id!='*')"),
            params![account,id],|r|r.get::<_,bool>(0))?{return Ok(false);}
        if let Some(value)=protected {
            self.db.execute("INSERT INTO adult_overrides VALUES(?1,?2,?3,?4)
                ON CONFLICT(account,target,id) DO UPDATE SET protected=excluded.protected",params![account,target,id,value])?;
        }else{
            self.db.execute("DELETE FROM adult_overrides WHERE account=?1 AND target=?2 AND id=?3",params![account,target,id])?;
        }
        Ok(true)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locked_catalog_does_not_expose_cross_category_adult_channels(){
        let mut db=Library::memory().unwrap();
        let p=db.profile("portal","A").unwrap();
        db.category("portal","live","normal","General").unwrap();
        db.category("portal","live","adult","18+ Adult").unwrap();
        let row=|id:&str|Item{id:id.into(),kind:"live".into(),title:id.into(),parent:None,raw:"{}".into(),added:None};
        db.merge_category("portal","live","normal",&[row("normal"),row("restricted")],true).unwrap();
        db.merge_category("portal","live","adult",&[row("restricted")],true).unwrap();
        db.favorite(p,"live","restricted",true).unwrap();
        assert!(db.adult_channel(p,"restricted").unwrap());
        db.with_parental_lock(true,|db|->Result<()>{
            assert_eq!(db.cached_categories(p,"live")?.len(),1);
            assert_eq!(db.catalog_counts(p,"live")?.all,1);
            assert_eq!(db.server_catalog(p,"live",None,"",20,0,BrowseSort::Name,true)?.len(),1);
            assert!(db.server_favorite_entries(p,None,false,20,0)?.is_empty());
            assert!(db.search(p,"restricted",20,0)?.is_empty());
            assert!(db.entry(p,"live","restricted")?.is_none());
            Ok(())
        }).unwrap();
        assert!(db.entry(p,"live","restricted").unwrap().is_some());
        db.set_adult_override(p,"channel","restricted",Some(false)).unwrap();
        assert!(!db.adult_channel(p,"restricted").unwrap());
        db.set_adult_override(p,"channel","restricted",None).unwrap();
        assert!(db.adult_channel(p,"restricted").unwrap());
    }
}
