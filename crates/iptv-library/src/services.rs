use super::*;

pub(super) fn migrate(db: &Connection) -> Result<()> {
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version > 1 { return Err(rusqlite::Error::InvalidQuery); }
    if version == 0 {
        let tx = db.unchecked_transaction()?;
        tx.execute_batch(include_str!("../schema.sql"))?;
        tx.execute_batch("
            CREATE TABLE IF NOT EXISTS series_episodes(
                account TEXT NOT NULL, series TEXT NOT NULL, season TEXT NOT NULL,
                id TEXT NOT NULL, title TEXT NOT NULL, season_order INTEGER NOT NULL,
                episode_order INTEGER NOT NULL, PRIMARY KEY(account,series,season,id));
            CREATE TABLE IF NOT EXISTS episode_identity(account TEXT NOT NULL, series TEXT NOT NULL, season TEXT NOT NULL, id TEXT NOT NULL, watch_id TEXT NOT NULL, PRIMARY KEY(account,series,season,id));
            CREATE TABLE IF NOT EXISTS series_coverage(
                account TEXT NOT NULL, series TEXT NOT NULL, complete INTEGER NOT NULL,
                PRIMARY KEY(account,series));
            CREATE INDEX IF NOT EXISTS watch_recent ON watch(profile,last_played);
            CREATE INDEX IF NOT EXISTS media_title ON media(account,kind,title);
            PRAGMA user_version=1;
        ")?;
        tx.commit()?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EpisodeRecord {
    pub season: String,
    pub id: String,
    // Same JSON tuple identity used by the existing desktop player.
    pub watch_id: String,
    pub title: String,
    pub season_order: i64,
    pub episode_order: i64,
}

#[derive(Clone, Debug)]
pub struct EpisodeState {
    pub episode: EpisodeRecord,
    pub watched: bool,
    pub position: i64,
}

#[derive(Clone, Debug)]
pub struct SeriesStatus {
    pub episodes: Vec<EpisodeState>,
    pub complete: bool,
}
impl SeriesStatus {
    pub fn next_unwatched(&self) -> Option<&EpisodeState> {
        self.episodes.iter().find(|e| !e.watched)
    }
    pub fn caught_up(&self) -> bool {
        self.complete && !self.episodes.is_empty() && self.next_unwatched().is_none()
    }
}

impl Library {
    /// Replace the hierarchy only after a complete traversal; partial refreshes
    /// merge known rows without deleting cached episodes or watch state.
    pub fn merge_series(&mut self, account: &str, series: &str,
                        episodes: &[EpisodeRecord], complete: bool) -> Result<()> {
        let tx = self.db.transaction()?;
        if complete {
            for table in ["series_episodes", "episode_identity"] {
                tx.execute(&format!("DELETE FROM {table} WHERE account=?1 AND series=?2"), params![account,series])?;
            }
        }
        for e in episodes {
            tx.execute("INSERT INTO series_episodes VALUES(?1,?2,?3,?4,?5,?6,?7)
                ON CONFLICT(account,series,season,id) DO UPDATE SET title=excluded.title,season_order=excluded.season_order,episode_order=excluded.episode_order",
                params![account,series,e.season,e.id,e.title,e.season_order,e.episode_order])?;
            tx.execute("INSERT INTO episode_identity VALUES(?1,?2,?3,?4,?5)
                ON CONFLICT(account,series,season,id) DO UPDATE SET watch_id=excluded.watch_id",
                params![account,series,e.season,e.id,e.watch_id])?;
        }
        tx.execute("INSERT INTO series_coverage VALUES(?1,?2,?3) ON CONFLICT(account,series) DO UPDATE SET complete=excluded.complete",params![account,series,complete])?;
        tx.commit()
    }

    pub fn series_status(&self, profile: i64, series: &str) -> Result<SeriesStatus> {
        let complete = self.db.query_row("SELECT c.complete FROM series_coverage c JOIN profiles p ON p.account=c.account WHERE p.id=?1 AND c.series=?2",params![profile,series],|r|r.get(0)).optional()?.unwrap_or(false);
        let mut stmt = self.db.prepare("SELECT e.season,e.id,i.watch_id,e.title,e.season_order,e.episode_order,COALESCE(w.watched,0),COALESCE(w.position,0)
            FROM profiles p JOIN series_episodes e ON e.account=p.account
            JOIN episode_identity i ON i.account=e.account AND i.series=e.series AND i.season=e.season AND i.id=e.id
            LEFT JOIN watch w ON w.profile=p.id AND w.kind='episode' AND w.id=i.watch_id
            WHERE p.id=?1 AND e.series=?2 ORDER BY e.season_order,e.episode_order,e.season,e.id")?;
        let episodes = stmt.query_map(params![profile,series],|r| Ok(EpisodeState {
            episode: EpisodeRecord {season:r.get(0)?,id:r.get(1)?,watch_id:r.get(2)?,title:r.get(3)?,season_order:r.get(4)?,episode_order:r.get(5)?},
            watched:r.get(6)?,position:r.get(7)?
        }))?.collect::<Result<Vec<_>>>()?;
        Ok(SeriesStatus { episodes, complete })
    }

    /// Mark only known episodes; a future episode starts unwatched.
    /// through is an inclusive episode watch identity.
    pub fn mark_series(&mut self, profile: i64, series: &str, season: Option<&str>,
                       through: Option<&str>, watched: bool) -> Result<usize> {
        let status = self.series_status(profile,series)?;
        let mut selected: Vec<_> = status.episodes.iter().filter(|e| season.map_or(true, |s| e.episode.season == s)).collect();
        if let Some(id) = through {
            let end = selected.iter().position(|e| e.episode.watch_id == id).ok_or(rusqlite::Error::InvalidQuery)?;
            selected.truncate(end+1);
        }
        let tx = self.db.transaction()?;
        for e in &selected {
            tx.execute("INSERT INTO watch(profile,kind,id,position,duration,watched) VALUES(?1,'episode',?2,0,0,?3)
                ON CONFLICT(profile,kind,id) DO UPDATE SET watched=excluded.watched,position=CASE WHEN excluded.watched=0 THEN 0 ELSE watch.position END",
                params![profile,e.episode.watch_id,watched])?;
        }
        tx.commit()?;
        Ok(selected.len())
    }

    pub fn catalog_coverage(&self, profile: i64, kind: &str) -> Result<(u64,u64)> {
        self.db.query_row("SELECT COUNT(*),COALESCE(SUM(CASE WHEN s.complete=1 THEN 1 ELSE 0 END),0)
            FROM profiles p JOIN categories c ON c.account=p.account
            LEFT JOIN sync_state s ON s.account=c.account AND s.kind=c.kind AND s.category=c.id
            WHERE p.id=?1 AND c.kind=?2 AND c.id!='*' AND NOT EXISTS(SELECT 1 FROM exclusions x WHERE x.profile=p.id AND x.kind=c.kind AND x.category=c.id)",
            params![profile,kind],|r|Ok((r.get(0)?,r.get(1)?)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn episode(season: &str, n: i64) -> EpisodeRecord {
        EpisodeRecord {season:season.into(),id:n.to_string(),watch_id:format!("{season}/{n}"),title:format!("Episode {n}"),season_order:season.parse().unwrap(),episode_order:n}
    }
    #[test]
    fn series_marks_are_scoped_and_new_episodes_reopen_completion() {
        let mut db=Library::memory().unwrap();
        let a=db.profile("portal","A").unwrap();
        let b=db.profile("portal","B").unwrap();
        let mut episodes=vec![episode("1",1),episode("2",1)];
        db.merge_series("portal","show",&episodes,true).unwrap();
        db.mark_series(a,"show",Some("1"),None,true).unwrap();
        assert_eq!(db.series_status(a,"show").unwrap().next_unwatched().unwrap().episode.season,"2");
        db.mark_series(a,"show",None,None,true).unwrap();
        assert!(db.series_status(a,"show").unwrap().caught_up());
        assert!(!db.series_status(b,"show").unwrap().caught_up());
        episodes.push(episode("2",2));
        db.merge_series("portal","show",&episodes,true).unwrap();
        assert!(!db.series_status(a,"show").unwrap().caught_up());
        db.merge_series("portal","show",&[],false).unwrap();
        assert_eq!(db.series_status(a,"show").unwrap().episodes.len(),3);
    }
    #[test]
    fn unknown_series_is_not_caught_up() {
        let db=Library::memory().unwrap();
        let p=db.profile("portal","A").unwrap();
        assert!(!db.series_status(p,"missing").unwrap().caught_up());
    }
}

#[cfg(test)]
mod migration_tests {
    use super::*;
    #[test]
    fn legacy_database_preserves_watch_and_is_idempotent() {
        let db=Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("../schema.sql")).unwrap();
        db.execute("INSERT INTO profiles VALUES(1,'account','Default')",[]).unwrap();
        db.execute("INSERT INTO watch VALUES(1,'movie','1',120,600,0,1)",[]).unwrap();
        migrate(&db).unwrap();
        migrate(&db).unwrap();
        let lib=Library { db };
        assert_eq!(lib.watch_state(1,"movie","1").unwrap(),Some((120,false)));
        assert_eq!(lib.db.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0)).unwrap(),1);
    }
    #[test]
    fn future_database_is_rejected() {
        let db=Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA user_version=999").unwrap();
        assert!(migrate(&db).is_err());
    }
}
