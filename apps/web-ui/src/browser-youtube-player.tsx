import { useEffect, useMemo, useRef, useState } from 'react';
import { ChevronLeft } from 'lucide-react';
import { Button, IconButton } from './ui';
import { YouTubeProgressSession } from './youtube-progress';
import type { ServerApi, YouTubeVideo } from './server-api';
import type { PlayerState } from './contracts';

type Frame = { url: string; origin: string; session: string };
export function BrowserYouTubePlayer({ api, video, back, changed, official }: {
  api: ServerApi; video: YouTubeVideo; back: () => void; changed: () => void; official: () => Promise<void>;
}) {
  const [frame,setFrame] = useState<Frame>();
  const [attempt,setAttempt] = useState(0);
  const [failure,setFailure] = useState('');
  const [notice,setNotice] = useState('');
  const iframe = useRef<HTMLIFrameElement>(null);
  const progress = useMemo(() => new YouTubeProgressSession(api,video.id,changed,() => setNotice('Unable to save or restore playback progress.')),[api,video.id,changed]);
  useEffect(() => {
    let active = true;
    setFailure(''); setFrame(undefined);
    void Promise.all([api.youtubeStatus(),progress.open()]).then(([status,resumeMs]) => {
      if (!active) return;
      if (!status.connected || !status.embed_origin) throw Error('Embedded player is not configured.');
      const origin = new URL(status.embed_origin);
      if (origin.protocol !== 'https:' || origin.origin !== status.embed_origin || origin.origin === location.origin) throw Error('Invalid embedded player origin.');
      const session = crypto.randomUUID();
      const url = new URL('/youtube-embed',origin.origin);
      url.searchParams.set('v',video.id);
      url.searchParams.set('start',String(Math.floor(resumeMs/1000)));
      url.searchParams.set('session',session);
      setFrame({url:url.href,origin:origin.origin,session});
    }).catch(error => { if(active) setFailure(error instanceof Error ? error.message : 'Embedded player unavailable.'); });
    return () => { active = false; void progress.flush(); };
  },[api,video.id,progress,attempt]);
  useEffect(() => {
    if (!frame) return;
    let timeout = window.setTimeout(() => setFailure('YouTube did not initialize. Check the player origin or browser extensions.'),25_000);
    const receive = (event: MessageEvent) => {
      if (event.source !== iframe.current?.contentWindow || event.origin !== frame.origin) return;
      const msg = event.data;
      if (!msg || typeof msg !== 'object' || msg.type !== 'youtube-player' || msg.session !== frame.session) return;
      if (msg.status === 'error') {
        window.clearTimeout(timeout);
        setFailure('YouTube could not play this video. Try the official website.');
        return;
      }
      if (!['loading','ready','playing','paused','buffering','ended'].includes(msg.status) ||
          typeof msg.positionMs !== 'number' || typeof msg.durationMs !== 'number' ||
          !Number.isFinite(msg.positionMs) || !Number.isFinite(msg.durationMs) ||
          msg.positionMs < 0 || msg.durationMs < 0 || msg.durationMs > 604800000) return;
      window.clearTimeout(timeout);
      setFailure('');
      progress.sample({status:msg.status as PlayerState['status'], positionMs:msg.positionMs, durationMs:msg.durationMs});
    };
    window.addEventListener('message',receive);
    return () => { window.clearTimeout(timeout); window.removeEventListener('message',receive); };
  },[frame,progress]);
  useEffect(() => {
    const save = () => { void progress.flush(); };
    window.addEventListener('pagehide',save);
    return () => window.removeEventListener('pagehide',save);
  },[progress]);
  const leave = () => { void progress.flush().finally(back); };
  return <div className="player youtube-player"><header><h1><IconButton label="Back" onClick={leave}><ChevronLeft/></IconButton>{video.title}</h1></header>
    <div className="player-content"><div className="youtube-embed-surface">
      {frame && !failure && <iframe ref={iframe} title={video.title + ' — YouTube'} src={frame.url}
        sandbox="allow-scripts allow-same-origin allow-presentation allow-popups allow-popups-to-escape-sandbox"
        referrerPolicy="no-referrer" allow="autoplay; encrypted-media; fullscreen; picture-in-picture" allowFullScreen />}
      {failure ? <div role="alert"><p>{failure}</p><Button onClick={() => setAttempt(v=>v+1)}>Retry</Button><Button onClick={() => void official().catch(() => setNotice('Official player unavailable.'))}>Play on YouTube</Button></div>
        : !frame && <p role="status">Opening YouTube…</p>}
    </div></div>
    <footer><p className="muted">Official YouTube controls. SponsorBlock and ad blocking are managed by your browser extensions, if supported.</p>{notice && <p role="status">{notice}</p>}</footer>
  </div>;
}
