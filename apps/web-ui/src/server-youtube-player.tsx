import { useEffect, useMemo, useRef, useState } from 'react';
import { ChevronLeft, Pause, Play, RotateCcw, RotateCw } from 'lucide-react';
import { Button, IconButton } from './ui';
import { clock } from './catalog';
import { usePlaybackFocus } from './navigation';
import { usePlayback } from './platform';
import { createSegmentSkipper, normalizeSegments, type Segment } from './segments';
import { YouTubeProgressSession } from './youtube-progress';
import type { ServerApi, YouTubeVideo } from './server-api';
import type { PlaybackSource } from './server-playback';

export function NativeYouTubePlayer({ api, video, back, changed, official }: {
  api: ServerApi; video: YouTubeVideo; back: () => void; changed: () => void; official: () => Promise<void>;
}) {
  const frame = useRef<HTMLDivElement>(null);
  const navigate = usePlaybackFocus();
  const [notice,setNotice] = useState('');
  const [segments,setSegments] = useState<Segment[]>([]);
  const [undo,setUndo] = useState<number>();
  const progress = useMemo(() => new YouTubeProgressSession(api, video.id, changed, () => setNotice('Unable to save or restore playback progress.')), [api,video.id,changed]);
  const source = useMemo<PlaybackSource>(() => ({
    async open(signal) {
      const resumeMs = await progress.open();
      if (signal.aborted) throw new DOMException('Cancelled','AbortError');
      return { id: video.id, youtubeVideoId: video.id, kind: 'progressive', url: '', resumeMs, onDemand: true };
    },
    sample(_media,state) { progress.sample(state); },
    close() { return progress.flush(); },
  }), [progress,video.id]);
  const player = usePlayback('video',video.id,frame,false,0,undefined,source);
  const state = player?.state;
  const send = player?.send;
  const skipper = useRef<ReturnType<typeof createSegmentSkipper> | undefined>(undefined);
  useEffect(() => {
    let active = true;
    void api.youtubePreferences().then(async prefs => {
      if (!prefs.categories.length) return;
      const result = await api.youtubeSegments(video.id);
      if (active) setSegments(result.segments.filter(s => prefs.categories.includes(s.category)).map(s => ({startMs:s.segment[0]*1000,endMs:s.segment[1]*1000})));
    }).catch(() => { if (active) setNotice('SponsorBlock metadata unavailable.'); });
    return () => { active = false; };
  }, [api,video.id]);
  useEffect(() => {
    skipper.current = state?.seekable ? createSegmentSkipper(normalizeSegments(segments,state.durationMs)) : undefined;
    setUndo(undefined);
  },[segments,state?.durationMs,state?.seekable]);
  useEffect(() => {
    if (!state?.seekable || state.status !== 'playing') return;
    const segment = skipper.current?.sample(state.positionMs,true);
    if (segment) {
      send?.({type:'seekTo',value:segment.endMs});
      setUndo(segment.startMs);
    }
  },[state?.positionMs,state?.status,state?.seekable,send]);
  const playing = state?.playWhenReady && !['error','ended'].includes(state.status);
  const leave = () => { void progress.flush().finally(back); };
  return <div className="player video" onKeyDown={navigate}><header><h1><IconButton label="Back" onClick={leave}><ChevronLeft /></IconButton>{video.title}</h1></header>
    <div className="player-content"><div ref={frame} className="video-surface native-video">
      {(!state || state.status === 'error') ? <div className="tv-status" role="alert">{state?.error ?? 'Native playback unavailable'} <Button onClick={() => send?.({type:'retry'})}>Retry</Button><Button onClick={() => void official().catch(() => setNotice('Official player unavailable.'))}>Play on YouTube</Button></div>
        : ['loading','buffering'].includes(state.status) ? <div className="tv-status" role="status">Opening YouTube…</div> : null}
    </div></div>
    <footer><input className="seek" type="range" aria-label="Playback position" min={0} max={state?.durationMs || 1} value={state?.positionMs ?? 0} disabled={!state?.seekable}
      onKeyDown={event => { if (['ArrowLeft','ArrowRight'].includes(event.key)) { event.preventDefault(); send?.({type:'seekBy',value:event.key === 'ArrowLeft' ? -5000 : 5000}); } }}
      onChange={event => send?.({type:'seekTo',value:Number(event.target.value)})} />
      <div className="playback-controls" data-focus-zone>
        <IconButton label={playing ? 'Pause' : 'Play'} onClick={() => send?.({type:playing ? 'pause' : 'play'})}>{playing ? <Pause/> : <Play/>}</IconButton>
        <Button aria-label="Back 10 seconds" disabled={!state?.seekable} onClick={() => send?.({type:'seekBy',value:-10000})}><RotateCcw/></Button>
        <Button aria-label="Forward 10 seconds" disabled={!state?.seekable} onClick={() => send?.({type:'seekBy',value:10000})}><RotateCw/></Button>
        <span className="playback-time">{clock((state?.positionMs ?? 0)/1000)} / {clock((state?.durationMs ?? 0)/1000)}</span>
        {undo !== undefined && <Button onClick={() => { const position = skipper.current?.undo(undo); if (position !== undefined) send?.({type:'seekTo',value:position}); setUndo(undefined); }}>Undo segment skip</Button>}
      </div>{notice && <small role="status">{notice}</small>}
    </footer>
  </div>;
}
