import { useCallback, useEffect, useState } from 'react';
import { ArrowDown, ChevronDown, Clapperboard, Clock, Film, Heart, House, List, Menu, Play, Search, Settings, Tv, Users, X } from 'lucide-react';
import { createRoot } from 'react-dom/client';
import { getMedia, recentChannels, type Media } from './catalog';
import { Browse, Details, Home, LibraryList } from './library';
import { useDirectionalFocus } from './navigation';
import { Catchup, Live, Player } from './playback';
import { SessionContext, useSession, type Modal } from './session';
import { Downloads, ManageCategories, ModalView, Portals, Profiles, SettingsPage } from './settings';
import { toggle, useStore, type Profile } from './store';
import { Button, IconButton } from './ui';
import { Pair, YouTube } from './youtube';
import './styles.css';

const links = [
  ['home', 'Home', House], ['live', 'Live TV', Tv], ['movies', 'Movies', Film],
  ['series', 'TV Series', Clapperboard], ['youtube', 'YouTube', Play], ['search', 'Search', Search],
  ['favorites', 'Favorites', Heart], ['history', 'Watch History', Clock], ['downloads', 'Downloads', ArrowDown],
  ['portals', 'Portals', List], ['settings', 'Settings', Settings],
] as const;

function pathFromHash() {
  return window.location.hash.slice(1).split('/').filter(Boolean).map(segment => {
    try { return decodeURIComponent(segment); } catch { return segment; }
  });
}

function Sidebar({ page }: { page: string }) {
  const { state, profile, setState, go } = useSession();
  const [expanded, setExpanded] = useState(false);
  const [mobile, setMobile] = useState(false);
  const compact = ['home', 'live', 'catchup'].includes(page);
  const active = ({ catchup: 'live', pair: 'youtube', profiles: 'settings', categories: 'settings' } as Record<string, string>)[page] ?? page;
  const visit = (path: string) => { setMobile(false); setExpanded(false); go(path); };
  return <aside className={`sidebar ${mobile ? 'mobile-open' : ''}`}>
    <div className="sidebar-brand"><span><Play fill="currentColor" /></span><strong>IPTV Desktop</strong>
      <IconButton label={mobile ? 'Close navigation' : 'Open navigation'} className="mobile-menu" aria-expanded={mobile} onClick={() => setMobile(!mobile)}>{mobile ? <X /> : <Menu />}</IconButton>
    </div>
    <div className="sidebar-body"><div className="profile-control">
      <Button aria-expanded={expanded} onClick={() => setExpanded(!expanded)}><span className="avatar">●</span><strong>{profile.name}</strong><ChevronDown /></Button>
      {expanded && <div className="profile-popover panel">{state.profiles.map((entry, index) => <Button key={index} primary={state.active === index} onClick={() => { setState(current => ({ ...current, active: index })); setExpanded(false); }}>{entry.name}</Button>)}
        <Button onClick={() => visit('profiles')}><Users />Manage profiles</Button></div>}
    </div><nav aria-label="Main navigation">{links.filter(([id]) => !compact || !['search', 'favorites', 'history'].includes(id)).map(([id, label, Icon]) =>
      <a key={id} href={`#${id}`} aria-current={active === id ? 'page' : undefined} onClick={event => { event.preventDefault(); visit(id); }}><Icon /><span>{label}</span></a>)}
      {compact && <details className="library-nav"><summary>Library</summary>{links.filter(([id]) => ['search', 'favorites', 'history'].includes(id)).map(([id, label, Icon]) =>
        <a key={id} href={`#${id}`} onClick={event => { event.preventDefault(); visit(id); }}><Icon />{label}</a>)}</details>}
    </nav><div className="connection"><span className={state.portal >= 0 ? 'good' : 'muted'}>●</span>{state.portal >= 0 ? 'Portal connected' : 'Portal disconnected'}</div></div>
  </aside>;
}

function App() {
  const [state, setState] = useStore();
  const [route, setRoute] = useState(() => {
    const startup = links.find(([, label]) => label === state.settings['Startup screen'])?.[0];
    return pathFromHash().length ? pathFromHash() : [startup ?? 'home'];
  });
  const [modal, setModal] = useState<Modal | null>(null);
  const [notice, setNotice] = useState('');
  const page = route[0] ?? 'home';
  const profile = state.profiles[state.active] ?? state.profiles[0];
  const go = useCallback((path: string) => {
    const hash = path.split('/').map(encodeURIComponent).join('/');
    if (window.location.hash.slice(1) !== hash) window.location.hash = hash;
  }, []);
  useDirectionalFocus();

  useEffect(() => {
    const read = () => { setRoute(pathFromHash()); setModal(null); };
    window.addEventListener('hashchange', read);
    return () => window.removeEventListener('hashchange', read);
  }, []);
  useEffect(() => { document.querySelector('main')?.scrollTo(0, 0); }, [page]);
  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      if (event.key === 'Escape' && !event.defaultPrevented && !document.querySelector('dialog[open]') && page !== 'home') {
        if (page === 'video') go(`${getMedia(route[1]).kind === 'Movies' ? 'movies' : 'series'}/${route[1]}`);
        else if (page === 'catch-player') go(`catchup/${route[1]}`);
        else if (page === 'youtube-player' || page === 'pair') go('youtube');
        else if (page === 'catchup') go(`live/${route[1]}`);
        else if (route.length > 1) go(page);
        else go('home');
      }
      if (!event.ctrlKey && !event.metaKey && event.key === '/' && !(event.target instanceof HTMLInputElement)) {
        event.preventDefault();
        go('search');
      }
    }
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [go, page, route]);
  useEffect(() => {
    if (!notice) return;
    const timer = window.setTimeout(() => setNotice(''), 2300);
    return () => window.clearTimeout(timer);
  }, [notice]);
  useEffect(() => {
    const timer = window.setInterval(() => {
      setState(current => {
        if (!current.downloads.some(entry => entry.status === 'Downloading' || entry.status === 'Queued')) return current;
        const busy = current.downloads.some(entry => entry.status === 'Downloading');
        const next = busy ? undefined : current.downloads.find(entry => entry.status === 'Queued')?.id;
        return { ...current, downloads: current.downloads.map(entry => {
          if (entry.id === next) return { ...entry, status: 'Downloading', size: 'Starting transfer…' };
          if (entry.status !== 'Downloading') return entry;
          const percent = Math.min(entry.percent + 5, 100);
          return { ...entry, percent, status: percent === 100 ? 'Completed' : 'Downloading', size: percent === 100 ? 'Available on server' : `${percent}% transferred` };
        }) };
      });
    }, 8000);
    return () => window.clearInterval(timer);
  }, [setState]);

  function updateProfile(change: (value: Profile) => Profile) {
    setState(current => ({ ...current, profiles: current.profiles.map((entry, index) => index === current.active ? change(entry) : entry) }));
  }
  function favorite(id: string) {
    updateProfile(current => ({ ...current, favorites: toggle(current.favorites, id) }));
  }
  function visible(item: Media) {
    return item.kind === 'YouTube' ? state.google : !profile.excluded[item.kind].includes(item.category);
  }
  function open(item: Media) {
    if (item.kind === 'Live TV') {
      updateProfile(current => ({
        ...current,
        recentChannels: [item.id, ...(current.recentChannels ?? (current.name === 'Personal' ? recentChannels : [])).filter(id => id !== item.id)].slice(0, 12),
      }));
    }
    go(`${({ Movies: 'movies', 'TV Series': 'series', 'Live TV': 'live', YouTube: 'youtube-player' })[item.kind]}/${item.id}`);
  }
  function start(item: Media, episode?: string) {
    if (item.kind === 'Live TV' || item.kind === 'YouTube') { open(item); return; }
    const episodeLabel = episode ?? (item.id === 'stranger' ? 'S3 E2 · The Mall Rats' : undefined);
    go(`video/${item.id}${episodeLabel ? '/' + episodeLabel : ''}`);
  }
  function download(item: Media, id = item.id, detail = `${item.kind === 'Movies' ? 'Movie' : 'Series'} · ${item.meta}`) {
    setState(current => {
      const existing = current.downloads.find(entry => entry.id === id);
      if (existing && existing.status !== 'Completed' && existing.status !== 'Failed') return current;
      const entry = { id, mediaId: item.id, detail, status: 'Queued' as const, percent: 0, size: 'Waiting' };
      return { ...current, downloads: existing ? current.downloads.map(row => row.id === id ? entry : row) : [...current.downloads, entry] };
    });
    setNotice(`${item.title} · Open Downloads to view transfer`);
  }

  let content;
  switch (page) {
    case 'home': content = <Home />; break;
    case 'live': content = <Live />; break;
    case 'catchup': content = <Catchup />; break;
    case 'movies': case 'series': content = route[1] ? <Details key={route[1]} item={getMedia(route[1])} /> : <Browse key={page} section={page === 'movies' ? 'Movies' : 'TV Series'} />; break;
    case 'search': case 'favorites': case 'history': content = <LibraryList key={route.join('/')} mode={page === 'search' ? 'Search' : page === 'favorites' ? 'Favorites' : 'Watch History'} />; break;
    case 'categories': content = <ManageCategories />; break;
    case 'profiles': content = <Profiles />; break;
    case 'settings': content = <SettingsPage />; break;
    case 'portals': content = <Portals />; break;
    case 'downloads': content = <Downloads />; break;
    case 'youtube': content = <YouTube />; break;
    case 'pair': content = <Pair />; break;
    case 'video': case 'catch-player': case 'youtube-player': content = <Player key={route.join('/')} mode={page} />; break;
    default: content = <Home />;
  }
  const player = ['video', 'catch-player', 'youtube-player'].includes(page);
  return <SessionContext.Provider value={{ route, go, state, setState, profile, updateProfile, favorite, visible, open, start, download, setModal }}>
    {player ? content : <div className={`shell page-${page}`}><Sidebar page={page} /><main id="content">{content}</main></div>}
    {modal && <ModalView key={JSON.stringify(modal)} modal={modal} />}
    {notice && <div className="toast" role="status">{notice}<Button onClick={() => { setNotice(''); go('downloads'); }}>Downloads</Button></div>}
  </SessionContext.Provider>;
}
createRoot(document.getElementById('root')!).render(<App />);
