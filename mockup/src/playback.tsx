import { useEffect, useRef, useState } from 'react';
import { Captions, ChevronLeft, ChevronRight, History, Maximize, Minimize, Pause, Play, RotateCcw, RotateCw, Settings, Volume2, VolumeX } from 'lucide-react';
import { channels, clock, getMedia, recorded, times, type Media } from './catalog';
import { Categories, useBrowse } from './library';
import { matches, useSession } from './session';
import { Artwork, Button, Empty, Favorite, Filter, Heading, IconButton, Meter, Row } from './ui';

function fullscreen(element: HTMLElement | null) {
  if (document.fullscreenElement) void document.exitFullscreen()?.catch(() => {});
  else void element?.requestFullscreen?.().catch(() => {});
}

export function Live() {
  const { route, go, open, profile, favorite } = useSession();
  const { tools, category, setCategory, items: available, list } = useBrowse('Live TV');
  const selected = getMedia(route[1] ?? 'sky');
  const channel = selected.kind === 'Live TV' ? selected : getMedia('sky');
  const [playing, setPlaying] = useState(true);
  const [muted, setMuted] = useState(false);
  const [full, setFull] = useState(false);
  const opener = useRef<HTMLButtonElement>(null);
  const exit = useRef<HTMLButtonElement>(null);
  function close() { setFull(false); opener.current?.focus({ preventScroll: true }); }
  useEffect(() => {
    if (!full) return;
    exit.current?.focus();
    function handleBack(event: KeyboardEvent) {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      close();
    }
    window.addEventListener('keydown', handleBack, true);
    return () => window.removeEventListener('keydown', handleBack, true);
  }, [full]);
  return <div className="live-page"><Heading title="Live TV">{tools}</Heading>
    <div className="live-layout">
      <Categories section="Live TV" value={category} change={setCategory} />
      <section className={`panel channel-list ${list ? 'compact-channels' : ''}`}><h3>{category} {category === 'All Channels' && '(684)'}</h3>
        {available.length ? available.map(item => <div key={item.id} className={`channel-row ${channel.id === item.id ? 'selected' : ''}`}>
          <button onFocus={() => open(item)} onClick={event => { opener.current = event.currentTarget; open(item); setPlaying(true); setFull(true); }}>
            <small>{String(channels.indexOf(item) + 1).padStart(3, '0')}</small><b>{item.logo}</b><span>{item.title}{item.catchup && <small className="accent">⌁ Catch-up</small>}</span>
          </button><Favorite title={item.title} active={profile.favorites.includes(item.id)} action={() => favorite(item.id)} />
        </div>) : <Empty />}
      </section>
      <section className="live-preview">
        <div className={`live-video ${full ? 'fixture-fullscreen' : ''}`}><span className="live-badge">LIVE</span>{full && <div>
          <IconButton label={playing ? 'Pause live TV' : 'Play live TV'} onClick={() => setPlaying(!playing)}>{playing ? <Pause /> : <Play />}</IconButton>
          <IconButton label={muted ? 'Unmute' : 'Mute'} onClick={() => setMuted(!muted)}>{muted ? <VolumeX /> : <Volume2 />}</IconButton>
          <IconButton ref={exit} label="Exit fullscreen" onClick={close}><Minimize /></IconButton>
        </div>}</div>
        <div className="live-title"><h2>{channel.title}</h2>{channel.catchup && <Button onClick={() => go(`catchup/${channel.id}`)}><History />Catch-up</Button>}</div>
        <p className="muted">{channel.id === 'sky' ? 'Premier League: Man City vs Liverpool' : 'Now playing · Live programming'}</p>
        <div className="epg-progress"><span>14:00 – 16:00</span><Meter value={.68} /><span className="accent">Live</span></div>
        <h3>Upcoming programs</h3>
        {['Premier League Highlights', 'Football Today', 'EFL: Leicester vs Leeds', 'The Locker Room'].map((name, i) => <div className="epg-row" key={name}><span>{['16:00 – 17:00', '17:00 – 18:00', '18:00 – 20:00', '20:00 – 21:00'][i]}</span>{channel.id === 'sky' ? name : ['Afternoon update', 'Today on TV', 'Evening program', 'Late edition'][i]}</div>)}
      </section>
    </div>
  </div>;
}

const dates = ['Wed 2', 'Thu 3', 'Fri 4', 'Sat 5', 'Sun 6', 'Mon 7', 'Today'];
export function Catchup() {
  const { route, go, visible, profile, favorite } = useSession();
  const channel = getMedia(route[1] ?? 'sky');
  const [day, setDay] = useState(5);
  const [text, setText] = useState('');
  const available = channels.filter(item => item.catchup && visible(item) && matches(item.title, text));
  return <><Heading title="Live TV / Catch-up" back={() => go(`live/${channel.id}`)}><Button onClick={() => go(`live/${channel.id}`)}>Go to live TV</Button></Heading>
    <div className="catch-layout"><aside className="panel catch-channels"><h3>Catch-up channels</h3><small>Only channels with recordings</small>
      <Filter label="Filter channels..." value={text} change={setText} />
      {available.length ? available.map(item => <div className={item.id === channel.id ? 'selected' : ''} key={item.id}><Row title={item.title} detail="Catch-up available" open={() => go(`catchup/${item.id}`)} trailing={<Favorite title={item.title} active={profile.favorites.includes(item.id)} action={() => favorite(item.id)} />} /></div>) : <Empty />}
    </aside><section className="panel guide"><h2>{channel.title}</h2><p className="accent">⌁ Catch-up available · Up to 7 days (example)</p>
      <div className="dates"><IconButton label="Previous day" disabled={day === 0} onClick={() => setDay(day - 1)}><ChevronLeft /></IconButton>
        {dates.map((date, index) => <Button key={date} primary={index === day} onClick={() => setDay(index)}>{date}</Button>)}
        <IconButton label="Next day" disabled={day === dates.length - 1} onClick={() => setDay(day + 1)}><ChevronRight /></IconButton>
      </div>
      <h3>{['Wednesday, Dec 2', 'Thursday, Dec 3', 'Friday, Dec 4', 'Saturday, Dec 5', 'Sunday, Dec 6', 'Monday, Dec 7', 'Today'][day]} · Recorded programs</h3>
      {recorded.map((title, index) => <button className={`program ${index === 3 && day === 5 ? 'selected' : ''}`} key={title} onClick={() => go(`catch-player/${channel.id}/${index}/${day}`)}><span>{times[index]}</span><strong>{title}</strong><span className="accent"><Play fill="currentColor" />Watch</span></button>)}
      <small>Recording availability and retention are provided by your portal.</small>
    </section></div></>;
}

export function Player({ mode }: { mode: 'video' | 'catch-player' | 'youtube-player' }) {
  const { route, go, state, setState, profile, updateProfile, favorite } = useSession();
  const item = getMedia(route[1] ?? 'stranger');
  const catchup = mode === 'catch-player';
  const youtube = mode === 'youtube-player';
  const showQueue = youtube && state.paired;
  const index = Number(route[2] ?? 3);
  const title = catchup ? recorded[index] ?? recorded[3] : item.title;
  const duration = catchup ? ([1, 2, 1, 2, 1, 2, 1, 2][index] ?? 2) * 3600 : item.seconds ?? 3000;
  const episode = !catchup && !youtube ? route[2] : undefined;
  const key = catchup ? `catch-${item.id}-${index}-${route[3] ?? 5}` : item.id;
  const [position, setPosition] = useState(() => {
    const progress = profile.progress[key] ?? (catchup && index === 3 ? .38 : 0);
    return progress >= 1 ? 0 : Math.round(progress * duration);
  });
  const [playing, setPlaying] = useState(true);
  const advancing = playing && position < duration;
  const [muted, setMuted] = useState(false);
  const [captions, setCaptions] = useState(false);
  const [options, setOptions] = useState(false);
  const [speed, setSpeed] = useState(1);
  const frame = useRef<HTMLDivElement>(null);
  const update = useRef(updateProfile);
  update.current = updateProfile;

  useEffect(() => {
    if (!playing || position >= duration) return;
    const timer = window.setTimeout(() => setPosition(Math.min(duration, position + speed)), 1000);
    return () => window.clearTimeout(timer);
  }, [playing, position, speed, duration]);

  useEffect(() => {
    update.current(current => ({
      ...current,
      progress: { ...current.progress, [key]: position / duration },
      history: catchup ? current.history : [item.id, ...current.history.filter(id => id !== item.id)],
    }));
  }, [position, duration, key, item.id, catchup]);

  function back() { go(catchup ? `catchup/${item.id}` : youtube ? 'youtube' : `${item.kind === 'Movies' ? 'movies' : 'series'}/${item.id}`); }
  function seek(delta: number) { setPosition(Math.max(0, Math.min(duration, position + delta))); }
  const queue = [...new Set([item.id, 'light', 'discovery-video', 'calculus', 'slow'])].slice(0, 4).map(getMedia);

  return <div ref={frame} className={`player ${mode} ${showQueue ? 'with-queue' : ''}`}>
    <header><div><h1><IconButton label="Back" onClick={back}><ChevronLeft /></IconButton>{item.title}{episode && <span>{episode}</span>}</h1>
      {catchup && <small className="accent">⌁ CATCH-UP · {Number(route[3] ?? 5) === 5 ? 'Mon Dec 7' : dates[Number(route[3])]} · {times[index]}</small>}
      {youtube && <small>YouTube · {item.category}</small>}</div>
      {catchup ? <Button onClick={() => go(`live/${item.id}`)}>Go live</Button> : youtube ? (showQueue && <small className="good">● Phone connected · Living Room TV</small>) : <div className="tools">
        <IconButton label="Captions" aria-pressed={captions} onClick={() => setCaptions(!captions)}><Captions /></IconButton>
        <IconButton label={muted ? 'Unmute' : 'Mute'} onClick={() => setMuted(!muted)}>{muted ? <VolumeX /> : <Volume2 />}</IconButton>
        <IconButton label="Fullscreen" onClick={() => fullscreen(frame.current)}><Maximize /></IconButton>
      </div>}
    </header>
    <div className="player-content"><div className="video-surface" style={{ backgroundColor: catchup || youtube ? item.color : '#3c263a' }}>
      {captions && <span className="caption">[Simulated playback]</span>}
    </div>{showQueue && <aside className="panel phone-queue"><h2>Up next</h2><small>Added from phone</small>
      {queue.map((video, i) => <button key={video.id} className={i === 0 ? 'selected' : ''} onClick={() => go(`youtube-player/${video.id}`)}><Artwork item={video} /><span><strong>{video.title}</strong><small>{video.category} · {i === 0 ? 'Playing now' : clock(video.seconds ?? 0)}</small></span></button>)}
      <Button onClick={() => setState(current => ({ ...current, paired: false }))}>Disconnect phone</Button>
    </aside>}</div>
    <footer>
      {catchup && <h2>{title}</h2>}
      <input className="seek" type="range" aria-label="Playback position" min="0" max={duration} value={position} onChange={event => setPosition(Number(event.target.value))} style={{ background: `linear-gradient(to right, var(--accent) ${position / duration * 100}%, var(--line) 0)` }} />
      <div className="playback-controls">
        <IconButton label={advancing ? 'Pause' : 'Play'} onClick={() => { if (position === duration) setPosition(0); setPlaying(!advancing); }}>{advancing ? <Pause /> : <Play />}</IconButton>
        <Button aria-label="Back 10 seconds" onClick={() => seek(-10)}><RotateCcw />{mode !== 'video' && '10'}</Button>
        <Button aria-label="Forward 10 seconds" onClick={() => seek(10)}>{mode !== 'video' && '10'}<RotateCw /></Button>
        <span className="playback-time">{clock(position)} / {clock(duration)}</span>
        {youtube && <Favorite title={item.title} active={profile.favorites.includes(item.id)} action={() => favorite(item.id)} />}
        {!catchup && <IconButton label="Playback settings" onClick={() => setOptions(!options)}><Settings /></IconButton>}
        <IconButton label="Fullscreen" onClick={() => fullscreen(frame.current)}><Maximize /></IconButton>
        {options && <select aria-label="Playback speed" value={speed} onChange={event => setSpeed(Number(event.target.value))}><option value={.5}>0.5×</option><option value={1}>1×</option><option value={1.5}>1.5×</option><option value={2}>2×</option></select>}
      </div>
    </footer>
  </div>;
}
