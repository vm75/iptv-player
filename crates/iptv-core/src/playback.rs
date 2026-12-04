//! Renderer-independent playback controls and status.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum TrackKind { Audio, Subtitle }
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Track { pub index:i32,pub label:String }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Aspect { Fit, Stretch, Fill }
#[derive(Clone,Debug,Default)]
pub struct PlaybackStatus {
    pub position:Option<u64>,pub duration:Option<u64>,pub seekable:bool,
    pub playing:bool,pub buffering:bool,pub volume:f64,pub muted:bool,pub rate:f64,
    pub resolution:Option<(i32,i32)>,pub video_codec:Option<String>,pub audio_codec:Option<String>,
}
pub trait PlaybackEngine {
    fn status(&self)->PlaybackStatus;
    fn pause(&self,paused:bool)->Result<(),String>;
    fn seek(&self,seconds:u64)->Result<(),String>;
    fn rate(&self,rate:f64)->Result<(),String>;
    fn volume(&self,volume:f64)->Result<(),String>;
    fn mute(&self,muted:bool)->Result<(),String>;
    fn tracks(&self,kind:TrackKind)->Vec<Track>;
    fn select_track(&self,kind:TrackKind,index:Option<i32>)->Result<(),String>;
    fn stop(&self);
}
pub fn skip_target(position:u64,duration:Option<u64>,delta:i64)->u64 {
    let target=if delta<0{position.saturating_sub(delta.unsigned_abs())}else{position.saturating_add(delta as u64)};
    duration.map_or(target,|d|target.min(d))
}
pub fn validate_rate(rate:f64)->Result<f64,String>{
    if rate.is_finite() && (0.5..=2.0).contains(&rate){Ok(rate)}else{Err("Playback speed must be between 0.5 and 2.0".into())}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn skip_clamps(){assert_eq!(skip_target(5,Some(100),-10),0);assert_eq!(skip_target(95,Some(100),30),100);assert_eq!(skip_target(5,None,30),35);}
    #[test]fn rate_bounds(){assert!(validate_rate(f64::NAN).is_err());assert!(validate_rate(0.25).is_err());assert_eq!(validate_rate(1.5).unwrap(),1.5);}
}
