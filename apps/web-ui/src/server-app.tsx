import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { ArrowDown, Captions, ChevronDown, ChevronLeft, Film, Heart, House, Clock, Maximize, Menu, Minimize, Pause, Pencil, Play, RotateCcw, RotateCw, Search, Settings, Tv, Volume2, VolumeX, Users, X } from 'lucide-react';
import type { ServerBridge, SavedGrant } from './server-bridge';
import { BrowseOrderControls } from './browse-order';
import { ServerApi, itemKey, type BrowseSort, type ServerCategory, type ServerProfile, type ServerItem, type ServerKind, type Selection, type HistoryRow, type ServerEvent, type YouTubeVideo, type YouTubeChannel, type YouTubeLibraryItem, type Transfer, type TransferSelection } from './server-api';
import { ServerPlayback } from './server-playback';
import { captureFocus, focusSection, restoreFocus, useBackLayer, useDirectionalFocus, usePlaybackFocus, useViewState, ViewEntry } from './navigation';
import { isTv, usePlayback } from './platform';
import { browserPlayer } from './browser-player';
import { ActionDialog, Artwork, ArtworkLoader, Button, Card, Dialog, Empty, Favorite, Filter, Heading, IconButton, Meter, Row, RowArtwork, Shelf, Tabs, Thumbnail } from './ui';
import { clock, type Media } from './catalog';
import { ServerYouTube, YouTubeSettings, VideoDetails, usePage } from './server-youtube';
import logoUrl from './logo.png';

type Page = 'Home' | 'Live TV' | 'Movies' | 'TV Series' | 'Search' | 'Favorites' | 'Watch History' | 'Settings' | 'YouTube' | 'Downloads' | 'Details' | 'Player';
let nextEntry = 10000;
type Route = { page: Page; item?: ServerItem; selection?: Selection; episode?: string; settingsTab?: string; youtubeChannel?: YouTubeChannel };
type NavigationEntry = { route: Route; entry: number; focus?: ReturnType<typeof captureFocus> };
type BrowserTrail = { scope: string; entries: NavigationEntry[]; index: number };
const newHistoryScope = () => Date.now().toString(36) + '-' + (++nextEntry).toString(36) + '-' + Math.random().toString(36).slice(2);
function routeHash(route: Route) { return '#' + route.page.toLowerCase().replaceAll(' ', '-'); }
function writeBrowserEntry(trail: BrowserTrail, replace: boolean) {
  const current = trail.entries[trail.index];
  // Keep titles, selections, profile IDs and credentials out of browser history.
  // A history entry is only an opaque pointer into this mounted profile's memory.
  const state = { iptvNavigation: { scope: trail.scope, index: trail.index, entry: current.entry } };
  if (replace) window.history.replaceState(state, '', routeHash(current.route));
  else window.history.pushState(state, '', routeHash(current.route));
}
const kinds: Record<string, ServerKind> = { 'Live TV': 'live', Movies: 'movie', 'TV Series': 'series' };
const names: Record<ServerItem['kind'], Media['kind']> = { live: 'Live TV', movie: 'Movies', series: 'TV Series', episode: 'TV Series' };
type ArtworkOptions = { detail?: boolean; catalogId?: string | null };
function logoArtwork(item: ServerItem) {
  return isTv && item.kind === 'live' && item.logo_available
    ? '/api/v1/artwork?' + new URLSearchParams({ kind: item.kind, id: item.id, logo_only: 'true' }) : undefined;
}
function artwork(grantId: string, item: ServerItem, { detail = false, catalogId }: ArtworkOptions = {}) {
  if (isTv) return item.artwork ? '/artwork?' + new URLSearchParams({ grant: grantId, url: item.artwork }) : undefined;
  // History uses episode watch IDs. The artwork endpoint takes the visible parent's catalog ID.
  const id = item.kind === 'episode' ? catalogId : (item.artwork || item.logo_available) && item.id;
  const kind = item.kind === 'episode' ? 'series' : item.kind;
  return id ? '/api/v1/artwork?' + new URLSearchParams({ kind, id, detail: String(detail) }) : undefined;
}
const media = (item: ServerItem, grantId: string, options?: ArtworkOptions): Media => ({
  id: itemKey(item.kind, item.id), title: item.title, kind: names[item.kind],
  color: ['#374958', '#16465c', '#695441', '#48585f'][[...item.title].reduce((n, c) => n + c.charCodeAt(0), 0) % 4],
  meta: item.kind === 'live' ? item.title : item.watched ? 'Watched' : item.position > 0 ? 'Resume at ' + clock(item.position) : '',
  category: '',
  artwork: artwork(grantId, item, options),
  fallbackArtwork: logoArtwork(item),
});
const errorText = (error: unknown) => error instanceof Error ? error.message : 'Server operation failed';

function useLoad<T>(key: string, revision: number, load: () => Promise<T>, enabled = true) {
  const [result, setResult] = useState<{ key: string; value?: T; error?: string; loading: boolean }>({ key, loading: enabled });
  const loader = useRef(load);
  loader.current = load;
  useEffect(() => {
    if (!enabled) return;
    let active = true;
    setResult(old => ({ key, value: old.key === key ? old.value : undefined, loading: true }));
    void loader.current().then(value => {
      if (active) setResult({ key, value, loading: false });
    }, error => {
      if (active) setResult(old => ({ key, value: old.key === key ? old.value : undefined, loading: false, error: errorText(error) }));
    });
    return () => { active = false; };
  }, [key, revision, enabled]);
  return result.key === key ? result : { key, loading: enabled };
}

function Status({ result, retry }: { result: { error?: string; loading: boolean }; retry: () => void }) {
  return result.error ? <p role="alert" className="muted">{result.error} <Button onClick={retry}>Retry</Button></p>
    : result.loading ? <p role="status" className="muted">Loading…</p> : null;
}

export function ServerApp({ bridge }: { bridge: ServerBridge }) {
  const [grants, setGrants] = useState<SavedGrant[]>([]);
  const [active, setActive] = useState(() => localStorage.getItem('stalker-active-grant') ?? '');
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState('');
  const [label, setLabel] = useState('');
  const [url, setUrl] = useState('');
  const [token, setToken] = useState('');
  const [client, setClient] = useState('');
  const [legacyToken, setLegacyToken] = useState(!bridge.login);
  const [password, setPassword] = useState('');
  const [allowHttpMedia, setAllowHttpMedia] = useState(false);
  useDirectionalFocus();
  const browser = bridge.platform === 'browser';
  useLayoutEffect(() => {
    const platform = browser ? 'browser-client' : 'tv';
    document.documentElement.classList.add(platform);
    return () => document.documentElement.classList.remove(platform);
  }, [browser]);
  useEffect(() => {
    void bridge.list().then(setGrants, e => setError(errorText(e))).finally(() => setLoading(false));
  }, [bridge]);
  const selected = grants.find(grant => grant.id === active);
  function choose(id: string) {
    setActive(id);
    if (id) localStorage.setItem('stalker-active-grant', id);
    else localStorage.removeItem('stalker-active-grant');
  }
  async function add() {
    setError('');
    setLoading(true);
    try {
      const address = browser ? location.origin : url;
      const next = legacyToken || !bridge.login
        ? await bridge.save(label, address, token, allowHttpMedia)
        : await bridge.login(label, address, client.trim(), password, allowHttpMedia);
      setGrants(next);
      setToken('');
      setPassword('');
      setClient('');
      setAllowHttpMedia(false);
      const added = next.find(grant => !grants.some(old => old.id === grant.id));
      if (added) choose(added.id);
      setLabel('');
      setUrl('');
    } catch (e) { setError(errorText(e)); }
    finally { setLoading(false); }
  }
  useEffect(() => { if (!selected && !loading) restoreFocus(); }, [selected, loading]);
  if (selected) return <ProfileConnection key={selected.id} bridge={bridge} grant={selected} chooseGrant={() => choose('')}
    setMediaPolicy={async value => setGrants(await bridge.setMediaPolicy(selected.id, value))} />;
  return <div className="list-page" style={{ padding: '40px', maxWidth: '960px', margin: 'auto' }}>
    <Heading title="Connect to Media Hub server" subtitle="Select an administrator-provisioned portal connection." />
    {loading && <p role="status">Loading…</p>}{error && <p role="alert">{error}</p>}
    {grants.map(grant => <Row key={grant.id} title={grant.label} detail={grant.url} open={() => choose(grant.id)}
      trailing={<Button disabled={loading} onClick={() => {
        setLoading(true);
        void bridge.remove(grant.id).then(setGrants, e => setError(errorText(e))).finally(() => setLoading(false));
      }}>Remove</Button>} />)}
    <form className="editor panel" onSubmit={event => { event.preventDefault(); void add(); }}>
      <h2>Add connection</h2>
      <label>Connection label<input value={label} required onChange={event => setLabel(event.target.value)} /></label>
      {!browser && <label>Server HTTPS URL<input type="url" value={url} required placeholder="https://iptv.example.net" onChange={event => setUrl(event.target.value)} /></label>}
      {bridge.login && <label><input type="checkbox" checked={legacyToken} onChange={event => setLegacyToken(event.target.checked)} />Use legacy client token</label>}
      {legacyToken || !bridge.login ? <label>Client token<input type="password" autoComplete="off" value={token} required onChange={event => setToken(event.target.value)} /></label> :
        <><label>Client ID<input autoComplete="username" required value={client} maxLength={64} onChange={event => setClient(event.target.value)} /></label>
        <label>Password<input type="password" autoComplete="current-password" required value={password} maxLength={256} onChange={event => setPassword(event.target.value)} /></label></>}
      {!browser && <label><input type="checkbox" checked={allowHttpMedia} onChange={event => setAllowHttpMedia(event.target.checked)} />Allow unencrypted provider media and artwork</label>}
      <Button primary type="submit" disabled={loading || !label.trim() || (!browser && !url.trim()) || (legacyToken || !bridge.login ? !token.trim() : !client.trim() || !password)}>Connect</Button>
    </form>
  </div>;
}

type ConnectionProps = {
  bridge: ServerBridge; grant: SavedGrant; chooseGrant: () => void; setMediaPolicy: (allow: boolean) => Promise<void>;
};

function ProfileConnection(props: ConnectionProps) {
  const storageKey = 'stalker-profile:' + props.grant.id;
  const [profileId, setProfileId] = useState<number | undefined>(() => {
    const id = Number(localStorage.getItem(storageKey));
    return Number.isSafeInteger(id) && id > 0 ? id : undefined;
  });
  const [unlockOnEntry, setUnlockOnEntry] = useState(false);
  const chooseProfile = (id?: number, unlock = false) => {
    setUnlockOnEntry(unlock);
    if (id === undefined) localStorage.removeItem(storageKey);
    else localStorage.setItem(storageKey, String(id));
    setProfileId(id);
  };
  // No route state, cached data or pending UI updates are reused across profiles.
  const loadArtwork = useMemo(() => props.bridge.transport(props.grant.id, profileId).artwork,
    [props.bridge, props.grant.id, profileId]);
  return <ArtworkLoader.Provider value={loadArtwork}>
    <Connected key={profileId ?? 'default'} {...props} profileId={profileId} chooseProfile={chooseProfile} unlockOnEntry={unlockOnEntry} />
  </ArtworkLoader.Provider>;
}

function Connected({ bridge, grant, chooseGrant, setMediaPolicy, profileId, chooseProfile, unlockOnEntry }: ConnectionProps & {
  profileId?: number; chooseProfile: (id?: number, unlock?: boolean) => void; unlockOnEntry: boolean;
}) {
  const api = useMemo(() => new ServerApi(bridge.transport(grant.id, profileId)), [bridge, grant.id, profileId]);
  const browserPlayback = bridge.platform === 'browser';
  const playback = useMemo(() => new ServerPlayback(api, grant.allowHttpMedia, browserPlayback), [api, grant.allowHttpMedia, browserPlayback]);
  const [route, setRoute] = useState<Route>(() => unlockOnEntry ? {page:'Settings',settingsTab:'Profile Management'} : {page:'Home'});
  const [unlockRequested, setUnlockRequested] = useState(unlockOnEntry);
  const consumeUnlock = useCallback(() => setUnlockRequested(false), []);
  const [entry, setEntry] = useState(() => ++nextEntry);
  const [revision, setRevision] = useState(0);
  const [identityRevision, setIdentityRevision] = useState(0);
  const [online, setOnline] = useState<boolean | null>(null);
  const [notice, setNotice] = useState('');
  const retry = useCallback(() => { api.invalidate(); setRevision(value => value + 1); }, [api]);
  const stack = useRef<NavigationEntry[]>([]);
  const browserTrail = useRef<BrowserTrail | null>(null);
  const resetBrowserHistory = useCallback((next: Route, id: number) => {
    if (!browserPlayback) return;
    const trail = { scope: newHistoryScope(), entries: [{ route: next, entry: id }], index: 0 };
    browserTrail.current = trail;
    writeBrowserEntry(trail, true);
  }, [browserPlayback]);
  useLayoutEffect(() => {
    if (!browserPlayback) return;
    resetBrowserHistory(route, entry);
    // The Connected component is remounted when its grant/profile changes.
    return () => { browserTrail.current = null; };
    // Initialize once per mounted profile, not on every route change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [browserPlayback, resetBrowserHistory]);
  const restore = useRef<ReturnType<typeof captureFocus> | undefined>(undefined);
  const enteringSection = useRef(false);
  const parentalChanged = useCallback((unlocked: boolean) => {
    api.invalidate();
    stack.current = [];
    restore.current = undefined;
    setRevision(value => value + 1);
    if (!unlocked) {
      const current = browserTrail.current?.entries[browserTrail.current.index];
      if (current) {
        // Do not allow Back/Forward to restore a protected item or its title after locking.
        const next: Route = current.route.page === 'Settings' ? current.route : { page: 'Home' };
        const id = current.route.page === 'Settings' ? current.entry : ++nextEntry;
        resetBrowserHistory(next, id);
        setEntry(id);
        setRoute(next);
      } else setRoute(previous => previous.page === 'Settings' ? previous : {page:'Home'});
    }
  }, [api, resetBrowserHistory]);
  useEffect(() => {
    const lock = () => { if (api.isAdultUnlocked()) { void api.lockAdult().catch(() => {}); api.clearAdultSession(); } };
    const restoreLocked = (event: PageTransitionEvent) => { if(event.persisted) parentalChanged(false); };
    window.addEventListener('pagehide', lock);
    window.addEventListener('pageshow', restoreLocked);
    return () => { window.removeEventListener('pagehide', lock); window.removeEventListener('pageshow', restoreLocked); lock(); };
  }, [api, parentalChanged]);
  const [profileOpen, setProfileOpen] = useState(false);
  const [mobileOpen, setMobileOpen] = useState(false);
  const [pendingProfile, setPendingProfile] = useState<{id:number; unlock:boolean}>();
  const profileButton = useRef<HTMLButtonElement>(null);
  const profileMenu = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (!profileOpen) return;
    const target = profileMenu.current?.querySelector<HTMLButtonElement>('button[data-active-profile="true"]')
      ?? profileMenu.current?.querySelector<HTMLButtonElement>('button');
    target?.focus({ preventScroll: true });
  }, [profileOpen]);
  const menuButton = useRef<HTMLButtonElement>(null);
  const info = useLoad('identity', identityRevision, async () => {
    const health = await api.health();
    if (health.api !== 1 || health.status !== 'ready') throw new Error('Unsupported or unavailable server');
    const [portals, profiles] = await Promise.all([api.portals(), api.profiles()]);
    const profile = profileId === undefined ? profiles.find(p => p.default) ?? profiles[0] : profiles.find(p => p.id === profileId);
    if (portals.length !== 1 || !profile || profiles.some(p => p.account !== portals[0].id)) throw new Error('Invalid server grant scope');
    return { portal: portals[0], profile, profiles };
  });
  const refreshProfiles = () => setIdentityRevision(value => value + 1);
  function switchProfile(id: number, unlock = false) {
    if (pendingProfile !== undefined || id === info.value?.profile.id) return;
    setProfileOpen(false);
    setPendingProfile({id,unlock});
    setRoute({ page: 'Home' }); // Unmount an active live preview before changing scope.
    setEntry(++nextEntry);
  }
  useEffect(() => {
    if (pendingProfile === undefined || route.page !== 'Home') return;
    let active = true;
    void playback.drain().then(async () => { if (api.isAdultUnlocked()) await api.lockAdult().catch(() => {}); if (active) chooseProfile(pendingProfile.id,pendingProfile.unlock); });
    return () => { active = false; };
  }, [pendingProfile, route.page, playback, api]);
  const identityFailed = useRef(false);
  identityFailed.current = !!info.error;
  useEffect(() => { void api.syncCatalog().catch(() => {}); }, [api]);
  useEffect(() => {
    let timer: number | undefined;
    let disconnected = false;
    const listener = (event: ServerEvent) => {
      if (event.topic === 'offline' || event.topic === 'unauthorized') {
        disconnected = true;
        setOnline(false);
        return;
      }
      if (event.topic === 'resync') {
        if (identityFailed.current) setIdentityRevision(value => value + 1);
        if (disconnected) void api.syncCatalog().catch(() => {});
        disconnected = false;
      }
      setOnline(true);
      if (event.topic === 'parental') {
        if (api.isAdultUnlocked()) { api.clearAdultSession(); parentalChanged(false); }
        else setRevision(value => value + 1);
      }
      if (event.topic === 'parental_rules' && !api.isAdultUnlocked()) parentalChanged(false);
      if (event.topic === 'profiles') setIdentityRevision(value => value + 1);
      if (timer !== undefined) window.clearTimeout(timer);
      api.invalidate(event.topic);
      timer = window.setTimeout(() => setRevision(value => value + 1), 250);
    };
    const unsubscribe = bridge.subscribe(listener);
    void bridge.connectEvents(grant.id, profileId).catch(() => setOnline(false));
    return () => {
      unsubscribe();
      if (timer !== undefined) window.clearTimeout(timer);
      void bridge.disconnectEvents().catch(() => {});
    };
  }, [api, bridge, grant.id, profileId, retry, parentalChanged]);
  const go = useCallback((next: Route, fromSidebar = false) => {
    const id = ++nextEntry;
    const trail = browserTrail.current;
    if (trail) {
      trail.entries[trail.index].focus = captureFocus();
      trail.entries.splice(trail.index + 1, Infinity, { route: next, entry: id });
      trail.index++;
      writeBrowserEntry(trail, false);
    } else stack.current.push({ route, entry, focus: captureFocus() });
    setEntry(id);
    restore.current = undefined;
    enteringSection.current = fromSidebar;
    setRoute(next);
  }, [route, entry]);
  useEffect(() => {
    if (!browserPlayback) return;
    function pop(event: PopStateEvent) {
      const trail = browserTrail.current;
      if (!trail) return;
      window.dispatchEvent(new Event('stalker-dismiss', { cancelable: true }));
      setProfileOpen(false);
      setMobileOpen(false);
      const target = event.state?.iptvNavigation;
      const record = target?.scope === trail.scope && Number.isSafeInteger(target.index)
        ? trail.entries[target.index] : undefined;
      if (!record || record.entry !== target.entry) {
        // Entries from a previous profile, a revoked unlock or a reloaded app
        // cannot restore old private route data.
        const next: Route = { page: 'Home' };
        const id = ++nextEntry;
        resetBrowserHistory(next, id);
        restore.current = undefined;
        enteringSection.current = true;
        setEntry(id);
        setRoute(next);
        return;
      }
      trail.entries[trail.index].focus = captureFocus();
      trail.index = target.index;
      restore.current = record.focus;
      enteringSection.current = !record.focus;
      setEntry(record.entry);
      setRoute(record.route);
    }
    window.addEventListener('popstate', pop);
    return () => window.removeEventListener('popstate', pop);
  }, [browserPlayback, resetBrowserHistory]);
  const back = useCallback(() => {
    if (!window.dispatchEvent(new Event('stalker-dismiss', { cancelable: true }))) return true;
    enteringSection.current = false;
    const trail = browserTrail.current;
    if (trail) {
      if (trail.index > 0) { window.history.back(); return true; }
      if (route.page !== 'Home') {
        const next: Route = { page: 'Home' };
        const id = ++nextEntry;
        resetBrowserHistory(next, id);
        setEntry(id); setRoute(next); return true;
      }
      return false;
    }
    const previous = stack.current.pop();
    if (previous) { restore.current = previous.focus; setEntry(previous.entry); setRoute(previous.route); return true; }
    if (route.page !== 'Home') { setEntry(++nextEntry); setRoute({ page: 'Home' }); return true; }
    return false;
  }, [route, resetBrowserHistory]);
  useLayoutEffect(() => {
    if (enteringSection.current) {
      focusSection();
      if (info.value || route.page === 'Home') enteringSection.current = false;
      return;
    }
    const snapshot = restore.current;
    restore.current = undefined;
    restoreFocus(snapshot);
    if (!snapshot) return;
    // The prior catalog may be loading asynchronously. Restore once its card
    // is present, unless the user has already resumed navigation.
    let observer: MutationObserver | undefined;
    const finish = () => { observer?.disconnect(); window.removeEventListener('keydown', finish); };
    observer = new MutationObserver(() => { if (restoreFocus(snapshot)) finish(); });
    if (!restoreFocus(snapshot)) {
      observer.observe(document.body, { childList: true, subtree: true });
      window.addEventListener('keydown', finish);
    }
    const timer = window.setTimeout(finish, 5000);
    return () => { finish(); window.clearTimeout(timer); };
  }, [route, !!info.value]);
  useEffect(() => {
    window.stalkerBack = back;
    const handle = (event: KeyboardEvent) => { if (event.key === 'Escape' && back()) event.preventDefault(); };
    window.addEventListener('keydown', handle);
    return () => { delete window.stalkerBack; window.removeEventListener('keydown', handle); };
  }, [back]);
  useBackLayer(mobileOpen && !profileOpen, () => { setMobileOpen(false); menuButton.current?.focus(); });
  useBackLayer(profileOpen, () => { setProfileOpen(false); profileButton.current?.focus(); });
  const open = (item: ServerItem) => {
    if (item.kind === 'live') go({ page: 'Live TV', item });
    else if (item.kind === 'movie' || item.kind === 'series') go({ page: 'Details', item });
  };
  const play = (item: ServerItem, selection?: Selection, episode?: string) => {
    if (!selection && item.kind !== 'movie' && item.kind !== 'live') { open(item); return; }
    go({ page: 'Player', item, selection: selection ?? { kind: item.kind as 'live' | 'movie', id: item.id }, episode });
  };
  async function favorite(item: ServerItem) {
    if (item.kind === 'episode') return;
    try { await api.favorite(item.kind, item.id, !item.favorite); setNotice(''); retry(); }
    catch (e) { setNotice(errorText(e)); }
  }
  const action = { api, grantId: grant.id, revision, retry, open, play, favorite, playback, back, notice: setNotice, openDownloads: () => go({ page: 'Downloads' }) };
  const links = [['Home', House], ['Live TV', Tv], ['Movies', Film], ['TV Series', Film], ['YouTube', Play],
    ['Search', Search], ['Favorites', Heart], ['Watch History', Clock], ['Downloads', ArrowDown], ['Settings', Settings]] as const;
  let content;
  if (!info.value && (route.page !== 'Home' || info.error)) content = <><Heading title="Server connection" />
    <Status result={info} retry={() => { setIdentityRevision(value => value + 1); retry(); }} /><Button onClick={chooseGrant}>Choose another connection</Button>{profileId !== undefined && <Button onClick={() => chooseProfile()}>Use default profile</Button>}</>;
  else switch (route.page) {
    case 'Home': content = <ServerHome {...action} bridge={bridge} grant={grant} />; break;
    case 'YouTube': content = <ServerYouTube key={entry} initialChannel={route.youtubeChannel} api={api} grant={grant} bridge={bridge} revision={revision} settings={() => go({ page: 'Settings', settingsTab: 'YouTube' })} />; break;
    case 'Live TV': case 'Movies': case 'TV Series': content = <ServerBrowse key={route.page} {...action} kind={kinds[route.page]} selected={route.item} />; break;
    case 'Details': content = route.item && <ServerDetails key={itemKey(route.item.kind, route.item.id)} {...action} item={route.item} />; break;
    case 'Player': content = route.item && route.selection && <ServerVideo key={JSON.stringify(route.selection)} playback={playback} selection={route.selection} title={route.item.title} episode={route.episode} back={back}
      backToHome={(browserTrail.current ? browserTrail.current.entries[browserTrail.current.index - 1] : stack.current.at(-1))?.route.page === 'Home'} />; break;
    case 'Search': case 'Favorites': case 'Watch History': content = <ServerList key={route.page} {...action} page={route.page} bridge={bridge} grant={grant} openChannel={channel=>go({page:'YouTube',youtubeChannel:channel})} />; break;
    case 'Downloads': content = <ServerDownloads {...action} />; break;
    case 'Settings': content = info.value && <ServerSettings api={api} bridge={bridge} grant={grant} portal={info.value.portal.label} profile={info.value.profile} profiles={info.value.profiles} portalId={info.value.portal.id}
      choose={chooseGrant} browser={browserPlayback} allowHttpMedia={!!grant.allowHttpMedia} setMediaPolicy={setMediaPolicy}
      switchProfile={switchProfile} refreshProfiles={refreshProfiles} initialTab={route.settingsTab} parentalChanged={parentalChanged} revision={revision} unlockRequested={unlockRequested} consumeUnlock={consumeUnlock} />; break;
    default: content = <><Heading title={route.page} /><Empty>Not available in A3.</Empty></>;
  }
  if (route.page === 'Player' && info.value) return <ViewEntry.Provider value={entry}>{content}</ViewEntry.Provider>;
  return <div className={'shell server-shell page-' + route.page.toLowerCase().replace(/ /g, '-')}>
    <aside className={`sidebar ${mobileOpen ? 'mobile-open' : ''}`}><div className="sidebar-brand"><img className="brand-logo" src={logoUrl} alt="" /><strong>Media Hub</strong>
      {bridge.platform === 'browser' && <IconButton ref={menuButton} className="mobile-menu" label={mobileOpen ? 'Close navigation' : 'Open navigation'}
        aria-expanded={mobileOpen} onClick={() => setMobileOpen(!mobileOpen)}>{mobileOpen ? <X /> : <Menu />}</IconButton>}
    </div>
      <div className="sidebar-body"><div className="profile-control">
        <Button ref={profileButton} aria-expanded={profileOpen} onClick={() => setProfileOpen(!profileOpen)}><span className="avatar">●</span><strong>{info.value?.profile.name ?? grant.label}</strong><ChevronDown /></Button>
        {profileOpen && <div className="profile-popover panel" ref={profileMenu}>
          {info.value?.profiles.map(profile => <Button key={profile.id} primary={profile.id === info.value?.profile.id} data-active-profile={profile.id === info.value?.profile.id} onClick={() => {
            if (profile.id === info.value?.profile.id) { setProfileOpen(false); profileButton.current?.focus(); }
            else switchProfile(profile.id);
          }}>{profile.name}</Button>)}
          <Button onClick={() => { setProfileOpen(false); go({ page: 'Settings', settingsTab: 'Profile Management' }, true); }}><Users />Manage profiles</Button>
          <Button onClick={chooseGrant}>Choose connection</Button>
        </div>}
      </div><nav aria-label="Main navigation">{links.map(([page, Icon]) => <a key={page} href={browserPlayback ? routeHash({ page }) : '#' + page} aria-current={route.page === page ? 'page' : undefined} onClick={event => {
        event.preventDefault(); setProfileOpen(false); setMobileOpen(false); go({ page }, true);
      }}><Icon /><span>{page}</span></a>)}</nav>
      <div className="connection"><span className={online ? 'good' : 'muted'}>●</span>{online ? 'Server connected' : online === false ? 'Server offline' : 'Connecting…'}</div></div>
    </aside>
    <main id="content"><div className="route-view">{notice && <p role="alert">{notice} <Button onClick={() => setNotice('')}>Dismiss</Button></p>}<ViewEntry.Provider value={entry}><div key={entry}>{content}</div></ViewEntry.Provider></div></main>
  </div>;
}

type Actions = { api: ServerApi; grantId: string; revision: number; retry: () => void; open: (item: ServerItem) => void;
  play: (item: ServerItem, selection?: Selection, episode?: string) => void; favorite: (item: ServerItem) => void;
  playback: ServerPlayback; back: () => boolean; notice: (message: string) => void; openDownloads: () => void };

function ItemCard({ item, grantId, catalogId, open, favorite, onHold }: {
  item: ServerItem; grantId: string; catalogId?: string | null; open: () => void; favorite?: () => void; onHold?: () => void;
}) {
  const [menu, setMenu] = useState(false);
  const close = () => setMenu(false);
  const action = useRef<HTMLButtonElement>(null);
  useBackLayer(menu, close);
  return <><Card item={media(item, grantId, { catalogId })} open={open} active={item.favorite}
    passiveFavorite={!!favorite} onHold={onHold ?? (favorite ? () => setMenu(true) : undefined)} />
    {menu && <Dialog title={item.title} close={close} initialFocus={action}><footer>
      <Button primary ref={action} onClick={() => { close(); favorite?.(); }}>{item.favorite ? 'Remove from favorites' : 'Add to favorites'}</Button>
    </footer></Dialog>}</>;
}

function ServerHome({ bridge, grant, ...actions }: Actions & { bridge: ServerBridge; grant: SavedGrant }) {
  const [selected, setSelected] = useState<YouTubeVideo>();
  useBackLayer(!!selected, () => setSelected(undefined));
  const queue = useLoad('youtube-home', actions.revision, async () => {
    const status = await actions.api.youtubeStatus().catch(() => undefined);
    if (!status?.connected) return [];
    return (await actions.api.youtubeQueue()).items;
  });
  const cards = queue.value?.map(video => <Card key={'youtube:' + video.id} item={{
    id: 'youtube:' + video.id, title: video.title, kind: 'YouTube', color: '#374958',
    meta: video.channel, category: video.channel,
    artwork: video.artwork ? (bridge.platform === 'android' ? '/artwork?' + new URLSearchParams({ grant: grant.id, url: video.artwork }) : video.artwork) : undefined,
  }} open={() => setSelected(video)} onHold={() => setSelected(video)} />);
  return <div className="home"><Heading title="Home" />
    <HomeShelf {...actions} view="live" title="Recently Opened Channels" />
    <HomeShelf {...actions} view="resume" title="Continue Watching" />
    <HomeShelf {...actions} view="next" title="Watch Next" extra={cards} extraCount={cards?.length ?? 0} />
    {queue.error && <p role="alert">YouTube Watch Next unavailable. <Button onClick={actions.retry}>Retry</Button></p>}
    {selected && <VideoDetails api={actions.api} bridge={bridge} grant={grant} video={selected} close={() => setSelected(undefined)} queued queueChanged={actions.retry} />}
  </div>;
}

function HomeShelf({ api, grantId, revision, retry, open, play, favorite, notice, view, title, extra, extraCount = 0 }: Actions & {
  view: 'live' | 'resume' | 'next'; title: string; extra?: ReactNode; extraCount?: number;
}) {
  const result = useLoad('home-' + view, revision, () => api.history(view));
  const [menu, setMenu] = useState<HistoryRow>();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const close = () => setMenu(undefined);
  useBackLayer(!!menu, close);
  async function markWatched(row: HistoryRow) {
    setSaving(true);
    setError('');
    try {
      if (row.item.kind === 'movie') await api.markMovie(row.item.id, true);
      else if (view === 'next' && row.catalog_id) await api.changeWatchNext(row.catalog_id,'latest');
      else if (row.episode && row.catalog_id) await api.markEpisode(row.catalog_id, row.episode[1], row.episode[2], true);
      close();
      retry();
    } catch (error) {
      setError(errorText(error));
    } finally {
      setSaving(false);
    }
  }
  async function changeNext(row: HistoryRow, action: 'hide' | 'latest') {
    if (!row.catalog_id) return;
    setSaving(true); setError('');
    try { await api.changeWatchNext(row.catalog_id, action); close(); retry(); }
    catch (e) { setError(errorText(e)); }
    finally { setSaving(false); }
  }
  return <><Shelf title={title}>{!result.value?.length && <Status result={result} retry={retry} />}{result.value?.length
      ? result.value.map(row => <ItemCard key={itemKey(row.item.kind, row.item.id)} item={row.item} grantId={grantId} catalogId={row.catalog_id}
        favorite={row.item.kind !== 'episode' ? () => favorite(row.item) : undefined}
        onHold={(row.item.kind !== 'episode' || (row.episode && row.catalog_id)) ? () => {
          setError('');
          setMenu(row);
        } : undefined} open={() => {
          if (row.item.kind === 'episode' && row.episode) {
            const [, season, episode] = row.episode;
            if (!row.catalog_id) { notice('Series is not available in the visible catalog'); return; }
            play(row.item, { kind: 'series', id: row.catalog_id, season, episode }, row.item.title);
          } else if (row.item.kind === 'live' || (view === 'resume' && row.item.kind === 'movie')) play(row.item);
          else open(row.item);
        }} />)
      : !result.loading && !result.error && !extraCount && <Empty>No titles yet</Empty>}{extra}</Shelf>
    {menu && <ActionDialog title={menu.item.title}
      subtitle={menu.item.kind === 'live' ? 'Live TV · Recently opened' : (menu.item.kind === 'movie' ? 'Movie' : 'TV series') + ' · ' + title}
      close={close} error={error} busy={saving} actions={[
        ...((menu.item.kind === 'episode' || (menu.item.kind === 'movie' && view === 'resume')) ? [{
          label: view === 'next' ? 'Mark latest as watched' : 'Mark as watched', primary: true, run: () => void markWatched(menu),
        }] : []),
        ...(view === 'next' && menu.catalog_id ? [{
          label: 'Remove from Watch Next', run: () => void changeNext(menu,'hide'),
        }] : []),
        ...(menu.item.kind !== 'episode' ? [{
          label: menu.item.favorite ? 'Remove from favorites' : 'Add to favorites',
          primary: menu.item.kind === 'live', run: () => { favorite(menu.item); close(); },
        }] : []),
      ]} />}</>;
}

function ServerBrowse({ api, grantId, revision, retry, open, favorite, playback, kind, selected, notice, play, openDownloads }: Actions & {
  kind: ServerKind; selected?: ServerItem;
}) {
  const [category, setCategory] = useViewState('server-category', '');
  const [text, setText] = useViewState('server-filter', '');
  const [limit, setLimit] = useViewState('server-limit', 100);
  const [refreshing, setRefreshing] = useState(false);
  const [editing, setEditing] = useState(false);
  const [sort, setSort] = useViewState<BrowseSort>('server-sort', 'name');
  const [pinFavorites, setPinFavorites] = useViewState('server-pin-favorites', true);
  const [list, setList] = useViewState('server-list', false);
  const [focused, setFocused] = useState<ServerItem>();
  const [preview, setPreview] = useState(selected);
  const [full, setFull] = useState(!!selected);
  const opener = useRef<HTMLElement | null>(null);
  const restoring = useRef(false);
  useEffect(() => {
    if (!focused || full || editing) return;
    const timer = window.setTimeout(() => setPreview(focused), 350);
    return () => window.clearTimeout(timer);
  }, [focused, full, editing]);
  function enterFullscreen(item: ServerItem, button: HTMLButtonElement) {
    opener.current = button;
    setPreview(item);
    setFull(true);
  }
  function exitFullscreen() {
    restoring.current = true;
    setFull(false);
  }
  useLayoutEffect(() => {
    if (full || !restoring.current) return;
    restoring.current = false;
    if (opener.current?.isConnected) opener.current.focus({ preventScroll: true });
    else restoreFocus();
  }, [full]);
  const categories = useLoad('categories-' + kind, revision, () => api.categories(kind));
  const counts = useLoad('counts-' + kind, revision, () => api.catalogCounts(kind));
  const result = useLoad(JSON.stringify(['catalog', kind, category, limit, sort, pinFavorites]), revision, async () => {
    const rows: ServerItem[] = [];
    for (let offset = 0; offset < limit; offset += 100) {
      if (category === 'favorites') {
        const page = await api.favorites(kind, offset, false, sort);
        rows.push(...page);
        if (page.length < 100) break;
      } else {
        const page = await api.catalog(kind, offset, category || undefined, '', 100, sort, pinFavorites);
        rows.push(...page.items);
        if (page.items.length < page.limit) break;
      }
    }
    return rows;
  });
  const title = names[kind];
  const items = result.value?.filter(item => item.title.toLowerCase().includes(text.trim().toLowerCase())) ?? [];
  const channel = preview ?? items[0];
  async function refresh() {
    setRefreshing(true);
    try { if (category === 'favorites') await api.favorites(kind, 0, true, sort); else await api.refresh(kind, category || undefined); retry(); notice(''); }
    catch (e) { notice(errorText(e)); }
    finally { setRefreshing(false); }
  }
  const live = kind === 'live';
  const capabilities = useLoad('browse-capabilities', 0, () => api.capabilities());
  const visibleCategories = categories.value?.filter(row => !row.hidden);
  const selectedCategory = visibleCategories?.find(value => value.id === category);
  const allLabel = live ? 'All Channels' : 'All ' + title;
  const categoryLabel = category === 'favorites' ? 'Favorites' : selectedCategory?.name ?? (live ? allLabel : title);
  const count = counts.value && (category === 'favorites' ? counts.value.favorites
    : category ? counts.value.categories[category] ?? 0 : counts.value.all);
  const more = (result.value?.length ?? 0) >= limit && (count === undefined || count > limit);
  const change = (id: string) => { setCategory(id); setLimit(100); setText(''); setFocused(undefined); setPreview(undefined); };
  return <><Heading title={title}><Filter label={'Filter ' + title.toLowerCase() + '...'} value={text} change={setText} />
    <div className="browse-actions" role="group" aria-label="Browse actions">
    <Button disabled={refreshing} aria-label={refreshing ? 'Refreshing…' : category === 'favorites' ? 'Refresh favorites' : category ? 'Refresh category' : 'Refresh categories'} onClick={() => void refresh()}>{refreshing ? 'Refreshing…' : 'Refresh'}</Button>
    <Button onClick={() => setList(!list)}>{list ? 'Grid view' : 'List view'}</Button>
    <BrowseOrderControls kind={kind} sort={sort} pinFavorites={pinFavorites} favoritesOnly={category === 'favorites'}
      changeSort={value => { setSort(value); setLimit(100); }}
      changePin={value => { setPinFavorites(value); setLimit(100); }} /></div></Heading>
    <div className={live ? 'live-layout' : 'browse-layout'}>
      <aside className="panel categories">
        <header><h3>Categories{visibleCategories && ` (${visibleCategories.length})`}</h3>
          <IconButton label="Edit categories" onClick={() => setEditing(true)}><Pencil /></IconButton></header>
        <Button primary={!category} aria-label={allLabel} aria-pressed={!category} onClick={() => change('')}>{allLabel}
          {counts.value && <small>{counts.value.all.toLocaleString()}</small>}</Button>
        <Button primary={category === 'favorites'} aria-label="Favorites" aria-pressed={category === 'favorites'} onClick={() => change('favorites')}>
          <Heart size={14} />Favorites{counts.value && <small>{counts.value.favorites.toLocaleString()}</small>}</Button>
        <Status result={categories} retry={retry} />
        {counts.error && <Status result={counts} retry={retry} />}
        {visibleCategories?.map(row => <Button key={row.id} primary={row.id === category} aria-label={row.name}
          aria-pressed={row.id === category} onClick={() => change(row.id)}>
          <span>{row.name}</span>{counts.value && <small>{(counts.value.categories[row.id] ?? 0).toLocaleString()}</small>}
        </Button>)}
      </aside>
      <section className={live ? `panel channel-list${list ? ' compact-channels' : ''}` : ''}>
        <h3>{categoryLabel}{count !== undefined && ` (${count.toLocaleString()})`}</h3>
        <Status result={result} retry={retry} />
        {!items.length && !result.loading && <Empty>{category === 'favorites' ? 'No favorites found' : 'Empty catalog. Refresh categories, select one, then refresh that category.'}</Empty>}
        {live ? items.map(item => {
          const number = item.channel_number == null ? undefined : String(item.channel_number).padStart(3, '0');
          const selected = channel?.id === item.id;
          const mark = item.title.trim().split(/\s+/u).slice(0, 3).map(word => Array.from(word)[0]).join('').toUpperCase();
          return <div key={item.id} className={`channel-row${selected ? ' selected' : ''}`}>
            <button aria-label={item.title} aria-description={number && `Channel ${number}`} aria-current={selected || undefined}
              onFocus={() => setFocused(item)} onClick={event => enterFullscreen(item, event.currentTarget)}>
              <small className="channel-number" aria-hidden="true">{number ?? '—'}</small>
              <b className="channel-mark" aria-hidden="true"><Thumbnail src={artwork(grantId, item)} fallback={logoArtwork(item)} /><span>{mark}</span></b>
              <span>{item.title}</span>
            </button>
            <Favorite title={item.title} active={item.favorite} action={() => favorite(item)} />
          </div>;
        }) : list ? items.map(item => <Row key={itemKey(item.kind, item.id)} title={item.title} detail={media(item, grantId).meta}
          leading={<RowArtwork src={artwork(grantId, item)} kind={item.kind} />}
          open={() => open(item)} trailing={<Favorite title={item.title} active={item.favorite} action={() => favorite(item)} />} />)
          : <div className="poster-grid">{items.map(item => <ItemCard key={itemKey(item.kind, item.id)} item={item} grantId={grantId} open={() => open(item)} favorite={() => favorite(item)} />)}</div>}
        {more && <Button onClick={() => setLimit(value => value + 100)}>Load more</Button>}
      </section>
      {live && <section className="live-preview">{channel ? <><ServerVideo key={channel.id} playback={playback} selection={{ kind: 'live', id: channel.id }} title={channel.title}
        live={{ full, exitFullscreen, guide: <GuideView api={api} id={channel.id} revision={revision} retry={retry} /> }} />{!full && <div className="actions">

        <AdultRule key={channel.id} api={api} target="channel" id={channel.id} retry={retry}/>
        {channel.catchup && <ArchivePicker key={'archive:' + channel.id} api={api} item={channel} play={play} />}
        {capabilities.value?.transfers === true && <TransferButton api={api} selection={{kind:'live',id:channel.id}}
          label="Record channel" notice={notice} after={openDownloads} />}
      </div>}</> : <Empty>Select a channel to play.</Empty>}</section>}
    </div>{editing && <CategoryEditor api={api} kind={kind} categories={categories} close={() => setEditing(false)} retry={retry}
      onHidden={id => { if (category === id) change(''); }} />}</>;
}

function CategoryEditor({ api, kind, categories, close, retry, onHidden }: {
  api: ServerApi; kind: ServerKind; categories: { value?: ServerCategory[]; loading: boolean; error?: string };
  close: () => void; retry: () => void; onHidden: (id: string) => void;
}) {
  const [saving, setSaving] = useState<string>();
  const [error, setError] = useState('');
  const [updated, setUpdated] = useState<Record<string, boolean>>({});
  useBackLayer(true, close);
  async function change(id: string, hidden: boolean) {
    if (saving) return;
    setSaving(id);
    setError('');
    try {
      await api.categoryVisibility(kind, id, hidden);
      setUpdated(values => ({ ...values, [id]: hidden }));
      if (hidden) onHidden(id);
      retry();
    } catch (e) { setError(errorText(e)); }
    finally { setSaving(undefined); }
  }
  return <Dialog title="Edit categories" className="category-dialog" close={close}>
    {!categories.value && <Status result={categories} retry={retry} />}
    {error && <p role="alert">{error}</p>}
    <div className="checkbox-list">{categories.value?.map(row => {
      const hidden = Object.hasOwn(updated, row.id) ? updated[row.id] : row.hidden;
      return <div key={row.id}><label><input type="checkbox" checked={!hidden} onChange={() => void change(row.id, !hidden)} />
        {row.name}<small className={hidden ? 'muted' : 'good'}>{saving === row.id ? 'Saving…' : hidden ? 'Excluded' : 'Visible'}</small></label>{kind==='live'&&<AdultRule api={api} target="category" id={row.id} retry={retry}/>}</div>;
    })}</div>
    <footer><Button primary onClick={close}>Done</Button></footer>
  </Dialog>;
}

function localDate(day: Date) {
  return [day.getFullYear(), String(day.getMonth()+1).padStart(2,'0'), String(day.getDate()).padStart(2,'0')].join('-');
}
function ArchivePicker({ api, item, play }: { api: ServerApi; item: ServerItem; play: Actions['play'] }) {
  const [open, setOpen] = useState(false);
  const [date, setDate] = useState(() => localDate(new Date()));
  const [revision, setRevision] = useState(0);
  const close = () => setOpen(false);
  useBackLayer(open,close);
  const result = useLoad('archive:' + item.id + ':' + date,revision,() => api.archive(item.id,date),open && !!date);
  function move(days: number) {
    const next = new Date(date + 'T12:00:00');
    if (!Number.isFinite(next.getTime())) return;
    next.setDate(next.getDate()+days);
    if (localDate(next) <= localDate(new Date())) setDate(localDate(next));
  }
  return <><Button onClick={() => { setOpen(true); setRevision(value => value+1); }}>Catch-up</Button>
    {open && <Dialog title={'Catch-up · ' + item.title} close={close}>
      <div className="actions">
        <Button onClick={() => move(-1)}>Previous day</Button>
        <label>Date<input type="date" aria-label="Archive date" value={date} max={localDate(new Date())}
          onChange={e => setDate(e.target.value)} /></label>
        <Button disabled={date >= localDate(new Date())} onClick={() => move(1)}>Next day</Button>
      </div>
      <Status result={result} retry={() => setRevision(value => value+1)} />
      <div className="rows">{result.value?.items.map(program => <Row key={program.id} title={program.title}
        detail={new Date(program.start*1000).toLocaleTimeString([], {hour:'2-digit',minute:'2-digit'}) + ' – ' + new Date(program.end*1000).toLocaleTimeString([], {hour:'2-digit',minute:'2-digit'})}
        open={() => { close(); play(item,{kind:'catchup',id:item.id,date,program:program.id},program.title); }} />)}</div>
      {!result.loading && !result.error && !result.value?.items.length && <Empty>No archived programmes for this date.</Empty>}
      <footer><Button onClick={close}>Back</Button></footer>
    </Dialog>}
  </>;
}

function TransferButton({ api, selection, label, notice, after }: {
  api: ServerApi; selection: TransferSelection; label: string; notice: (message: string) => void; after: () => void;
}) {
  const [busy,setBusy] = useState(false);
  async function enqueue() {
    if (busy) return;
    setBusy(true);
    try { await api.enqueueTransfer(selection); notice(''); after(); }
    catch (error) { notice(errorText(error)); }
    finally { setBusy(false); }
  }
  return <Button disabled={busy} onClick={() => void enqueue()}>{busy ? 'Queuing…' : label}</Button>;
}

function ServerDownloads({ api, revision, retry, play, notice }: Actions) {
  const [tick,setTick] = useState(0);
  const [busy,setBusy] = useState(false);
  const [deleting,setDeleting] = useState<Transfer>();
  const capabilities = useLoad('transfer-capabilities',revision,() => api.capabilities());
  const enabled = capabilities.value?.transfers === true;
  const result = useLoad('transfers',revision+tick,() => api.transfers(),enabled);
  const close = () => { if (!busy) setDeleting(undefined); };
  useBackLayer(!!deleting,close);
  useEffect(() => {
    if (!enabled) return;
    const timer = window.setInterval(() => setTick(value => value+1),2000);
    return () => window.clearInterval(timer);
  },[enabled]);
  async function change(job: Transfer, action: 'stop' | 'retry' | 'delete') {
    if (busy) return;
    setBusy(true);
    try {
      if (action === 'delete') { await api.removeTransfer(job.id); setDeleting(undefined); }
      else await api.changeTransfer(job.id,action);
      retry(); setTick(value => value+1); notice('');
    } catch (e) { notice(errorText(e)); }
    finally { setBusy(false); }
  }
  function open(job: Transfer) {
    if (job.state !== 'complete') return;
    const item: ServerItem = { id:String(job.id),kind:'movie',title:job.title,parent:null,added:null,favorite:false,watched:false,position:0 };
    play(item,{kind:'saved',id:String(job.id)});
  }
  const size = (bytes: number) => bytes >= 1024**3 ? (bytes/1024**3).toFixed(2)+' GB' : (bytes/1024**2).toFixed(1)+' MB';
  return <div className="list-page"><Heading title="Downloads and recordings" />
    <Status result={capabilities} retry={retry} />
    {!capabilities.loading && !capabilities.error && !enabled && <Empty>Set the server download directory to enable downloads and recordings.</Empty>}
    {enabled && <>
      <p className="muted">Saved media is shared by profiles on this portal. Captures queue while another stream uses the portal. Stop playback to start a queued recording or download.</p>
      {result.error && <Status result={result} retry={retry} />}
      {result.loading && !result.value && <Status result={result} retry={retry} />}
      <div className="rows">{result.value?.items.map(job => <Row key={job.id} title={job.title}
        detail={(job.kind === 'live' ? 'Recording' : 'Download') + ' · ' + job.state + ' · ' + size(job.bytes) + (job.error ? ' · ' + job.error : '')}
        open={job.state === 'complete' ? () => open(job) : undefined}
        trailing={<div className="actions">
          {['queued','running'].includes(job.state) && <Button disabled={busy} onClick={() => void change(job,'stop')}>{job.kind === 'live' && job.state === 'running' ? 'Stop recording' : 'Cancel'}</Button>}
          {job.state === 'complete' && <Button onClick={() => open(job)}>Play</Button>}
          {job.kind !== 'live' && ['failed','canceled'].includes(job.state) && <Button disabled={busy} onClick={() => void change(job,'retry')}>Retry</Button>}
          {['complete','failed','canceled'].includes(job.state) && <Button disabled={busy} onClick={() => setDeleting(job)}>Delete</Button>}
        </div>} />)}</div>
      {!result.loading && !result.error && !result.value?.items.length && <Empty>No downloads or recordings yet.</Empty>}
    </>}
    {deleting && <Dialog title="Delete saved media?" close={close}><p>{deleting.title}. This removes the saved file for all profiles on this portal.</p>
      <footer><Button disabled={busy} onClick={close}>Cancel</Button><Button primary disabled={busy} onClick={() => void change(deleting,'delete')}>Delete</Button></footer>
    </Dialog>}
  </div>;
}

function GuideView({ api, id, revision, retry }: { api: ServerApi; id: string; revision: number; retry: () => void }) {
  const result = useLoad('epg-' + id, revision, () => api.epg(id));
  const [now, setNow] = useState(() => Date.now() / 1000);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now() / 1000), 30_000);
    return () => window.clearInterval(timer);
  }, []);
  const time = (seconds: number) => new Date(seconds * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  const programs = result.value?.programs ?? [];
  const current = programs.find(program => program.start <= now && now < program.end);
  const upcoming = programs.filter(program => program.start > now);
  const range = (program: { start: number; end: number }) => `${time(program.start)} – ${time(program.end)}`;
  return <><Status result={result} retry={retry} />{result.value?.refresh_failed && <p className="muted">Showing cached guide; refresh failed.</p>}
    {current && <><p className="muted">{current.title}</p><div className="epg-progress">
      <span>{range(current)}</span><Meter value={(now - current.start) / (current.end - current.start)} /><span className="accent">Live</span>
    </div></>}
    <h3>Upcoming programs</h3>
    {upcoming.length ? upcoming.map((program, i) => <div className="epg-row" key={program.start + ':' + i}><span>{range(program)}</span>{program.title}</div>)
      : !result.loading && !result.error && <Empty>{programs.length ? 'No upcoming programs available' : 'No guide available'}</Empty>}</>;

}

function ServerDetails({ api, grantId, revision, retry, play, favorite, back, item, notice, openDownloads }: Actions & { item: ServerItem }) {
  const kind = item.kind === 'movie' ? 'movie' : 'series';
  const capabilities = useLoad('details-capabilities', 0, () => api.capabilities());
  const transfersEnabled = capabilities.value?.transfers === true;
  const details = useLoad('details-' + item.id, revision, () => api.details(kind, item.id));
  const watch = useLoad('watch-' + item.id, revision, () => api.watch(kind, item.id));
  const series = useLoad('series-' + item.id, revision, () => api.series(item.id), kind === 'series');
  const [season, setSeason] = useViewState('server-season', '');
  const [reverseEpisodes, setReverseEpisodes] = useViewState('server-episode-reverse', false);
  const [busy, setBusy] = useState(false);
  const current = watch.value ?? item;
  const seasons = new Map<string, NonNullable<typeof series.value>['episodes']>();
  for (const episode of series.value?.episodes ?? []) {
    const episodes = seasons.get(episode.season);
    if (episodes) episodes.push(episode);
    else seasons.set(episode.season, [episode]);
  }
  const currentSeason = seasons.has(season) ? season : seasons.keys().next().value;
  const episodes = (currentSeason && seasons.get(currentSeason)) || [];
  const seasonNumber = [...seasons.keys()].findIndex(id => id === currentSeason) + 1;
  const totals = series.value && `${seasons.size} ${seasons.size === 1 ? 'season' : 'seasons'} · ${series.value.episodes.length} ${series.value.episodes.length === 1 ? 'episode' : 'episodes'}`;
  const next = series.value?.episodes.find(episode => !episode.watched);
  const allWatched = !!series.value?.episodes.length && series.value.episodes.every(episode => episode.watched);
  const seasonWatched = episodes.length > 0 && episodes.every(episode => episode.watched);
  async function mark(change: () => Promise<unknown>) {
    setBusy(true);
    try { await change(); retry(); notice(''); } catch (e) { notice(errorText(e)); } finally { setBusy(false); }
  }
  async function refresh() {
    setBusy(true);
    try { await api.refreshSeries(item.id); retry(); notice(''); } catch (e) { notice(errorText(e)); } finally { setBusy(false); }
  }
  const presentation = media({ ...current, artwork: details.value?.artwork ?? current.artwork }, grantId, { detail: !!details.value?.artwork });
  const highlighted = current.favorite;
  return <><Heading title={item.title} back={back} /><section className={'detail-hero ' + (kind === 'movie' ? 'movie-hero' : '')}><Artwork item={presentation} /><div>
    <h2>{item.title}</h2><p className="muted">{[totals, presentation.meta].filter(Boolean).join(' · ')}</p>
    <div className="actions">{kind === 'movie' ? <Button primary onClick={() => play(current)}><Play fill="currentColor" />{current.position > 0 ? 'Resume' : 'Play'}</Button>
      : <Button primary disabled={!next} onClick={() => next && play(item, { kind: 'series', id: item.id, season: next.season, episode: next.id }, next.title)}><Play fill="currentColor" />Play next episode</Button>}
      <Button tabIndex={-1} className={highlighted ? 'is-favorite' : ''} aria-pressed={current.favorite} onClick={() => favorite(current)}>
        <Heart fill={highlighted ? 'currentColor' : 'none'} />{current.favorite ? 'Favorited' : 'Favorite'}
      </Button>

      {transfersEnabled && <TransferButton api={api} selection={{kind,id:item.id}} label={kind === 'movie' ? 'Download' : 'Download series'}
        notice={notice} after={openDownloads} />}
      {kind === 'series' && <Button disabled={busy || series.loading || !series.value?.complete || !series.value.episodes.length}
        onClick={() => void mark(() => api.markSeries(item.id, !allWatched))}>{allWatched ? 'Mark series unwatched' : 'Mark series watched'}</Button>}
      {kind === 'series' && watch.value && <Button disabled={busy} onClick={() => void mark(() => api.changeWatchNext(item.id,current.watch_next_tracked ? 'hide' : 'add'))}>{current.watch_next_tracked ? 'Remove from Watch Next' : 'Add to Watch Next'}</Button>}
      {kind === 'series' && <Button disabled={busy || !series.value?.complete || !series.value.episodes.length} onClick={() => void mark(() => api.changeWatchNext(item.id,'latest'))}>Mark latest as watched</Button>}
      {kind === 'series' && <Button disabled={busy || series.loading} onClick={() => void refresh()}>{busy || series.loading ? 'Loading episodes…' : 'Refresh episodes'}</Button>}
    </div><Status result={details} retry={retry} /><p className="synopsis" style={{ whiteSpace: 'pre-wrap' }}>{details.value?.details}</p>
  </div></section>{kind === 'series' && <><Status result={series} retry={retry} />
    <div className="episode-layout"><div className="panel season-list"><h4>Seasons{series.value && ` (${seasons.size})`}</h4>
      {[...seasons].map(([id, seasonEpisodes], index) => <Button key={id} primary={id === currentSeason} aria-pressed={id === currentSeason}
        onClick={() => setSeason(id)}>Season {index + 1}<span>{seasonEpisodes.length} {seasonEpisodes.length === 1 ? 'episode' : 'episodes'}</span></Button>)}</div>
      <div className="panel episode-list"><h4>{seasonNumber ? `Season ${seasonNumber} · Episodes (${episodes.length})` : 'Episodes'}</h4>
        {transfersEnabled && currentSeason && <TransferButton api={api} selection={{kind:'series',id:item.id,season:currentSeason}} label="Download season"
          notice={notice} after={openDownloads} />}
        {currentSeason && <Button disabled={busy || series.loading || !series.value?.complete || !episodes.length}
          onClick={() => void mark(() => api.markSeason(item.id, currentSeason, !seasonWatched))}>{seasonWatched ? 'Mark season unwatched' : 'Mark season watched'}</Button>}
        {currentSeason && <Button aria-pressed={reverseEpisodes} onClick={() => setReverseEpisodes(value => !value)}>{reverseEpisodes ? 'Oldest first' : 'Newest first'}</Button>}
        {series.value && !series.value.complete && <p className="muted">Refresh episodes to enable season and series watch actions.</p>}
        {(reverseEpisodes ? [...episodes].reverse() : episodes).map(episode => <Row key={episode.id} title={episode.title} detail={episode.watched ? 'Watched' : episode.position > 0 ? 'Resume at ' + clock(episode.position) : undefined}
        open={() => play(item, { kind: 'series', id: item.id, season: episode.season, episode: episode.id }, episode.title)}
        trailing={<div className="actions"><Button disabled={busy} onClick={() => void mark(() => api.markEpisode(item.id, episode.season, episode.id, !episode.watched))}>{episode.watched ? 'Mark unwatched' : 'Mark watched'}</Button>
          {transfersEnabled && <TransferButton api={api} selection={{kind:'series',id:item.id,season:episode.season,episode:episode.id}}
            label="Download episode" notice={notice} after={openDownloads} />}</div>} />)}{!episodes.length && !series.loading && !series.error && <Empty>No episodes returned by the portal.</Empty>}</div>
    </div></>}</>;
}

function ServerList(props: Actions & { page: 'Search' | 'Favorites' | 'Watch History'; bridge: ServerBridge; grant: SavedGrant; openChannel:(channel:YouTubeChannel)=>void }) {
  const { api, grantId, revision, retry, open, play, favorite, page, bridge, grant, openChannel } = props;
  const [text, setText] = useViewState('server-search-text', '');
  const [query, setQuery] = useState(text.trim());
  const [type, setType] = useViewState('server-result-kind', 'All');
  const [remoteQuery,setRemoteQuery] = useViewState('youtube-search-query','');
  const [remoteRevision,setRemoteRevision] = useState(0);
  const [selected,setSelected] = useState<YouTubeVideo>();
  const [actionError,setActionError] = useState('');
  useBackLayer(!!selected,()=>setSelected(undefined));
  useEffect(() => { const timer = window.setTimeout(() => setQuery(text.trim()), 350); return () => window.clearTimeout(timer); }, [text]);
  const isSearch=page==='Search';
  const status=useLoad('list-youtube-status',revision,()=>api.youtubeStatus());
  const connected=status.value?.connected===true;
  const showYouTube=type==='All'||type==='YouTube';
  const result = useLoad(page + ':' + query, revision, async (): Promise<HistoryRow[]> => {
    if (page === 'Watch History') return api.history();
    const rows = page === 'Favorites' ? await api.favorites() : query ? (await api.search(query)).items : [];
    return rows.map(item => ({ item, episode: null, last_played: 0 }));
  },type!=='YouTube');
  // Remote search is explicitly submitted, avoiding a quota-expensive
  // YouTube search for each keystroke. Local IPTV search stays incremental.
  const youtubeEnabled=connected&&showYouTube&&(!isSearch||!!remoteQuery&&remoteQuery===text.trim());
  const youtube=usePage<YouTubeLibraryItem>([page,remoteQuery,revision,remoteRevision].join(':'),youtubeEnabled,async cursor=>{
    if(!isSearch)return api.youtubeLibrary(page==='Favorites'?'favorites':'history',cursor);
    const response=await api.youtubeVideos(undefined,remoteQuery,cursor);
    return {...response,items:response.items.map(video=>({...video,kind:'video' as const}))};
  });
  const kinds = ['All', 'Live TV', 'Movies', 'TV Series', 'YouTube'];
  const rows = type==='YouTube'?[]:result.value?.filter(row => type === 'All' || names[row.item.kind] === type) ?? [];
  function submit(){
    const value=text.trim();
    if(!value||new TextEncoder().encode(value).length>200)return;
    if(remoteQuery!==value)setRemoteQuery(value);
    else void youtube.fetchPage();
  }
  function refreshYouTube(){setRemoteRevision(n=>n+1);}
  async function toggleYouTube(row:YouTubeLibraryItem){
    setActionError('');
    try{await api.setYouTubeFavorite(row.id,!row.favorite);refreshYouTube();}
    catch(e){setActionError(errorText(e));}
  }
  const imageFor=(row:YouTubeLibraryItem)=>row.artwork?(bridge.platform==='android'?'/artwork?'+new URLSearchParams({grant:grant.id,url:row.artwork}):row.artwork):undefined;
  const waitingForSubmit=isSearch&&connected&&showYouTube&&!!text.trim()&&remoteQuery!==text.trim();
  const showLocal=type!=='YouTube';
  return <div className="list-page"><Heading title={page} />
    {isSearch && <form className="global-search-form" onSubmit={e=>{e.preventDefault();submit();}}>
      <Filter label="Search all media..." value={text} change={setText} />
      {connected&&showYouTube&&<Button type="submit" disabled={!text.trim()||new TextEncoder().encode(text.trim()).length>200}>Search YouTube</Button>}
    </form>}
    <Tabs options={kinds} value={type} change={setType} />
    {showLocal&&<><Status result={result} retry={retry} />
      <div className="rows">{rows.map(({ item, episode, catalog_id }) => {
        const image = artwork(grantId, item, { catalogId: catalog_id });
        const fallback = logoArtwork(item);
        return <Row key={itemKey(item.kind, item.id)} title={item.title} detail={media(item, grantId).meta || names[item.kind]}
          leading={<RowArtwork src={image} fallback={fallback} kind={item.kind} />}
          open={() => {
            if (item.kind === 'episode' && episode && catalog_id) play(item, { kind: 'series', id: catalog_id, season: episode[1], episode: episode[2] }, item.title);
            else open(item);
          }} trailing={item.kind !== 'episode' && <Favorite title={item.title} active={item.favorite} action={() => favorite(item)} />} />;
      })}</div>
      {!rows.length && !result.loading && !result.error && <Empty>{isSearch&&!query?'Enter a title to search':type==='All'?'No IPTV matches found':'No matches found'}</Empty>}
    </>}
    {showYouTube&&(connected||type==='YouTube')&&<section className="youtube-list-section" aria-label="YouTube results">
      {type==='All'&&<h3>YouTube</h3>}
      {status.error?<Status result={status} retry={retry}/>:!connected?(!status.loading&&<Empty>Connect YouTube in Settings for this profile.</Empty>):<>
        {isSearch&&!text.trim()?<Empty>Enter a title to search YouTube.</Empty>:waitingForSubmit?<p className="muted">Select Search YouTube or press Enter to find videos.</p>:<>
          <Status result={youtube} retry={()=>void youtube.fetchPage()}/>
          {actionError&&<p role="alert">{actionError}</p>}
          {page==='Watch History'&&<p className="muted">Videos marked watched in Media Player. External YouTube history is not imported.</p>}
          <div className="rows">{youtube.items.map(row=><Row key={'youtube:'+row.id} title={row.title}
            detail={row.kind==='channel'?'YouTube · Subscription':row.channel+' · YouTube'+(row.watched?' · Watched':'')+(page==='Watch History'&&row.watched_at?' · '+new Date(row.watched_at*1000).toLocaleDateString():'')}
            leading={<RowArtwork src={imageFor(row)} kind={row.kind} />}
            open={()=>row.kind==='channel'?openChannel(row):setSelected(row)}
            trailing={<Favorite title={row.title} active={!!row.favorite} action={()=>void toggleYouTube(row)}/>}/>)}</div>
          {!youtube.items.length&&!youtube.loading&&!youtube.error&&<Empty>No YouTube {page==='Favorites'?'favorites':page==='Watch History'?'watch history':'matches'} found</Empty>}
          {youtube.next&&<Button disabled={youtube.loading} onClick={()=>void youtube.fetchPage(true)}>More YouTube results</Button>}
        </>}
      </>}
    </section>}
    {selected&&<VideoDetails key={selected.id} api={api} bridge={bridge} grant={grant} video={selected} close={()=>setSelected(undefined)} queueChanged={refreshYouTube}/>}
  </div>;
}

function ProfileManagement({ api, profile, profiles, switchProfile, refreshProfiles, revision, parentalChanged, unlockRequested, consumeUnlock }: {
  api: ServerApi; profile: ServerProfile; profiles: ServerProfile[];
  switchProfile: (id: number, unlock?: boolean) => void; refreshProfiles: () => void;
  revision: number; parentalChanged: (unlocked:boolean) => void; unlockRequested:boolean; consumeUnlock:()=>void;
}) {
  const [editing, setEditing] = useState<ServerProfile | 'new'>();
  const [adultRevision,setAdultRevision] = useState(0);
  const adult = useLoad('profile-parental',revision+adultRevision,()=>api.parentalStatus());
  const [unlockOpen,setUnlockOpen] = useState(false);
  const [pin,setPin] = useState('');
  const [adultBusy,setAdultBusy] = useState(false);
  const [adultError,setAdultError] = useState('');
  const closeUnlock = () => { if (!adultBusy) {setUnlockOpen(false);setPin('');setAdultError('');} };
  useBackLayer(unlockOpen,closeUnlock);
  useEffect(()=>{
    if (!unlockRequested || !adult.value) return;
    if (adult.value.configured && !adult.value.unlocked) setUnlockOpen(true);
    consumeUnlock();
  },[unlockRequested,adult.value,consumeUnlock]);
  async function unlock(){
    if(adultBusy || !/^\d{4}$/.test(pin)) return;
    setAdultBusy(true);setAdultError('');
    try { await api.unlockAdult(pin); setUnlockOpen(false);setPin('');setAdultRevision(n=>n+1);parentalChanged(true); }
    catch(e){setAdultError(errorText(e));}finally{setAdultBusy(false);}
  }
  async function lock(){
    if(adultBusy)return;
    setAdultBusy(true);setAdultError('');
    try{await api.lockAdult();}catch(e){setAdultError(errorText(e));}
    finally{setAdultBusy(false);setAdultRevision(n=>n+1);parentalChanged(false);}
  }
  const [name, setName] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const input = useRef<HTMLInputElement>(null);
  const close = () => { if (!busy) setEditing(undefined); };
  useBackLayer(!!editing, close);
  const edit = (target: ServerProfile | 'new') => {
    setName(target === 'new' ? '' : target.name);
    setError('');
    setEditing(target);
  };
  async function save() {
    if (!editing || !name.trim() || busy) return;
    setBusy(true);
    setError('');
    try {
      if (editing === 'new') await api.createProfile(name.trim());
      else await api.renameProfile(editing.id, name.trim());
      setEditing(undefined);
      refreshProfiles();
    } catch (e) { setError(errorText(e)); }
    finally { setBusy(false); }
  }
  return <><Heading title="Profile Management" subtitle="Separate Home, watch history, favorites and adult channel access.">
    <Button primary onClick={() => edit('new')}>+ Add Profile</Button></Heading>
    <Status result={adult} retry={()=>setAdultRevision(n=>n+1)}/>
    {adult.value && !adult.value.configured && <p className="muted">Set the global parental PIN in Portal Management first.</p>}
    {adultError&&!unlockOpen&&<p role="alert">{adultError}</p>}
    <div className="rows profile-rows">{profiles.map(row => {
      const active = row.id === profile.id;
      const unlocked = active && !!adult.value?.unlocked;
      return <Row key={row.id} title={row.name}
        detail={active ? 'Active' : 'Switch profile'} open={() => {if(!adultBusy)switchProfile(row.id);}}
        trailing={<div className="profile-row-actions">
          <Button disabled={adultBusy || !adult.value?.configured} onClick={()=>{
            if(unlocked)void lock();
            else if(active){setAdultError('');setUnlockOpen(true);}
            else switchProfile(row.id,true);
          }}>{unlocked?'Lock adult channels':'Unlock adult channels'}</Button>
          <IconButton label={'Edit ' + row.name} disabled={adultBusy} onClick={() => edit(row)}><Pencil /></IconButton>
        </div>} />;
    })}</div>
    {unlockOpen&&<Dialog className="password-dialog pin-dialog" title="Unlock adult channels" close={closeUnlock}>
      <p className="password-description">Enter the global PIN to unlock adult channels for {profile.name} in this session.</p>
      <div className="password-fields"><label>PIN<input type="password" inputMode="numeric" autoComplete="off" maxLength={4} disabled={adultBusy} value={pin} onChange={e=>setPin(e.target.value.replace(/\D/g,''))}/></label>
        {adultError&&<p className="password-error" role="alert">{adultError}</p>}</div>
      <footer><Button disabled={adultBusy} onClick={closeUnlock}>Cancel</Button><Button primary disabled={adultBusy||!/^\d{4}$/.test(pin)} onClick={()=>void unlock()}>{adultBusy?'Unlocking…':'Unlock'}</Button></footer>
    </Dialog>}
    {editing && <Dialog title={editing === 'new' ? 'Add profile' : 'Edit profile'} close={close} initialFocus={input}>
      <form className="editor" onSubmit={event => { event.preventDefault(); void save(); }}>
        <label>Profile name<input ref={input} value={name} maxLength={128} required onChange={event => setName(event.target.value)} /></label>
        {error && <p role="alert">{error}</p>}
        <footer><Button disabled={busy} onClick={close}>Cancel</Button>
          <Button primary type="submit" disabled={busy || !name.trim()}>{busy ? 'Saving…' : 'Save'}</Button></footer>
      </form>
    </Dialog>}
  </>;
}

function ClientPasswordSettings({ api }: { api: ServerApi }) {
  const [revision, setRevision] = useState(0);
  const status = useLoad('client-password', revision, () => api.passwordStatus());
  const [open, setOpen] = useState(false);
  const [password, setPassword] = useState('');
  const [confirm, setConfirm] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [saved, setSaved] = useState(false);
  const length = new TextEncoder().encode(password).length;
  const valid = length >= 12 && length <= 256 && password === confirm;
  const close = () => {
    if (busy) return;
    setOpen(false); setPassword(''); setConfirm(''); setError('');
  };
  useBackLayer(open, close);
  async function save() {
    if (!valid || busy) return;
    setBusy(true); setError('');
    try {
      await api.setPassword(password);
      setPassword(''); setConfirm(''); setOpen(false); setSaved(true);
      setRevision(value => value + 1);
    } catch (e) { setError(errorText(e)); }
    finally { setBusy(false); }
  }
  return <section className="portal-setting">
    <div><h3>Client password</h3><p className="muted">Shared by profiles on this connection. Set or reset from a token-connected session.</p></div>
    <Status result={status} retry={() => setRevision(value => value + 1)} />
    {status.value && <div className="portal-setting-actions"><span className="muted">{status.value.configured ? 'Password configured' : 'No password configured'}</span>
      {status.value.can_reset ? <Button onClick={() => { setSaved(false); setOpen(true); }}>{status.value.configured ? 'Reset password' : 'Set password'}</Button> : <p className="muted">To reset the password, connect using the original client token.</p>}</div>}
    {saved && <p role="status">Password saved. Existing password sessions have been signed out.</p>}
    {open && <Dialog className="password-dialog" title={status.value?.configured ? 'Reset password' : 'Set password'} close={close}>
      <p className="password-description">Choose a new password. Your saved client token authorizes this change.</p>
      <div className="password-fields">
        <label>New password<input type="password" autoComplete="new-password" maxLength={256} value={password} disabled={busy} onChange={event => setPassword(event.target.value)} /></label>
        <small>12–256 UTF-8 bytes</small>
        <label>Confirm password<input type="password" autoComplete="new-password" maxLength={256} value={confirm} disabled={busy} onChange={event => setConfirm(event.target.value)} /></label>
        {confirm && password !== confirm && <p className="password-error" role="alert">Passwords do not match.</p>}
        {error && <p className="password-error" role="alert">{error}</p>}
      </div>
      <p className="password-note">Saving signs out all existing password sessions for this connection.</p>
      <footer><Button disabled={busy} onClick={close}>Cancel</Button><Button primary disabled={!valid || busy} onClick={() => void save()}>{busy ? 'Saving…' : 'Save password'}</Button></footer>
    </Dialog>}
  </section>;
}

function ParentalSettings({api,changed,revision}: {api:ServerApi; changed:(unlocked:boolean)=>void; revision:number}) {
  const [localRevision,setLocalRevision]=useState(0);
  const status=useLoad('parental',revision+localRevision,()=>api.parentalStatus());
  const [open,setOpen]=useState(false);
  const [pin,setPin]=useState('');
  const [confirm,setConfirm]=useState('');
  const [busy,setBusy]=useState(false);
  const [error,setError]=useState('');
  const valid = /^\d{4}$/.test(pin) && pin===confirm;
  function close(){setOpen(false);setPin('');setConfirm('');setError('');}
  useBackLayer(open,()=>{if(!busy)close();});
  async function submit(){
    if(!open||busy||!valid)return;
    setBusy(true);setError('');
    try {
      await api.setParentalPin(pin);
      close();setLocalRevision(n=>n+1);changed(false);
    }catch(e){setError(errorText(e));}finally{setBusy(false);}
  }
  return <section className="portal-setting">
    <div><h3>Parental PIN</h3><p className="muted">One PIN for all profiles and portal connections on this server.</p></div>
    <Status result={status} retry={()=>setLocalRevision(n=>n+1)}/>
    {status.value && <div className="portal-setting-actions">
      <span className="muted" role="status">{status.value.configured?'PIN configured':'No PIN configured'}</span>
      {status.value.can_reset ? <Button disabled={busy} onClick={()=>setOpen(true)}>Reset PIN</Button> :
        <p className="muted">To reset the PIN, connect using the original client token.</p>}
    </div>}
    {open&&<Dialog className="password-dialog pin-dialog" title="Reset PIN" close={()=>{if(!busy)close();}}>
      <p className="password-description">Choose a four-digit PIN. Your saved client token authorizes this change. Saving locks adult channels for all profiles.</p>
      <div className="password-fields">
        <label>New PIN<input type="password" inputMode="numeric" autoComplete="off" maxLength={4} disabled={busy} value={pin} onChange={e=>setPin(e.target.value.replace(/\D/g,''))}/></label>
        <label>Confirm PIN<input type="password" inputMode="numeric" autoComplete="off" maxLength={4} disabled={busy} value={confirm} onChange={e=>setConfirm(e.target.value.replace(/\D/g,''))}/></label>
        {confirm&&confirm!==pin&&<p className="password-error" role="alert">PINs do not match.</p>}
        {error&&<p className="password-error" role="alert">{error}</p>}
      </div>
      <footer><Button disabled={busy} onClick={close}>Cancel</Button><Button primary disabled={busy||!valid} onClick={()=>void submit()}>{busy?'Saving…':'Save PIN'}</Button></footer>
    </Dialog>}
  </section>;
}

function AdultRule({api,target,id,retry}: {api:ServerApi;target:'category'|'channel';id:string;retry:()=>void}) {
  const [busy,setBusy]=useState(false);
  const [message,setMessage]=useState('');
  if(!api.isAdultUnlocked())return null;
  async function change(value:string){
    setBusy(true);setMessage('');
    try{await api.adultOverride(target,id,value==='auto'?null:value==='protect');setMessage('Saved');retry();}
    catch(e){setMessage(errorText(e));}finally{setBusy(false);}
  }
  return <div><select aria-label={target+' parental protection'} value="" disabled={busy} onChange={e=>void change(e.target.value)}>
    <option value="" disabled>Parental protection…</option><option value="protect">Always protect</option><option value="allow">Always allow</option><option value="auto">Automatic detection</option>
  </select>{message&&<small role="status">{message}</small>}</div>;
}

function ServerSettings({ api, bridge, grant, portal, portalId, profile, profiles, choose, allowHttpMedia, setMediaPolicy, switchProfile, refreshProfiles, initialTab, browser, parentalChanged, revision, unlockRequested, consumeUnlock }: {
  api: ServerApi; bridge: ServerBridge; grant: SavedGrant; portal: string; portalId: string; profile: ServerProfile; profiles: ServerProfile[]; choose: () => void;
  switchProfile: (id: number, unlock?: boolean) => void; refreshProfiles: () => void; initialTab?: string;
  unlockRequested: boolean; consumeUnlock: () => void;
  parentalChanged: (unlocked: boolean) => void; revision: number;
  allowHttpMedia: boolean; browser: boolean; setMediaPolicy: (allow: boolean) => Promise<void>;
}) {
  const [tab, setTab] = useViewState('server-settings-tab', initialTab ?? 'Portal Management');
  const [status, setStatus] = useState('');
  const [busy, setBusy] = useState(false);
  return <><Heading title="Settings" /><div className="settings-layout"><aside className="panel settings-nav">{['Portal Management', 'Profile Management', 'Local Library', 'YouTube'].map(name => <Button key={name} primary={name === tab} aria-pressed={name === tab} onClick={() => setTab(name)}>{name}</Button>)}</aside>
    <section className="panel settings-main">{tab !== 'Profile Management' && <h2>{tab}</h2>}
      {tab === 'Profile Management' ? <>
        <ProfileManagement api={api} profile={profile} profiles={profiles} switchProfile={switchProfile} refreshProfiles={refreshProfiles} revision={revision} parentalChanged={parentalChanged} unlockRequested={unlockRequested} consumeUnlock={consumeUnlock} />
      </> : tab === 'Portal Management' ? <div className="portal-settings">
        <section className="portal-setting">
          <div><h3>{portal}</h3><p className="muted">Portal connections are provisioned on the server.</p></div>
          <div className="portal-setting-actions"><Button onClick={choose}>Choose connection</Button>
            <Button disabled={busy} onClick={() => { setBusy(true); void api.connection(portalId, true).then(() => setStatus('Portal connected'), e => setStatus(errorText(e))).finally(() => setBusy(false)); }}>Connect portal</Button></div>
          {!browser && <label className="portal-policy"><input type="checkbox" checked={allowHttpMedia} onChange={() => {
            if (busy) return;
            setBusy(true);
            void setMediaPolicy(!allowHttpMedia).then(() => setStatus('Media setting saved'), e => setStatus(errorText(e))).finally(() => setBusy(false));
          }} /> Allow unencrypted provider media and artwork</label>}
          {status&&<p role="status">{status}</p>}
        </section>
        <ClientPasswordSettings api={api} />
        <ParentalSettings key="global" api={api} changed={parentalChanged} revision={revision} />
      </div> : tab === 'YouTube' ? <YouTubeSettings api={api} bridge={bridge} grant={grant} /> : <Empty>Not available in A3.</Empty>}</section>
  </div></>;
}

function ServerVideo({ playback, selection, title, episode, live, back, backToHome }: {
  playback: ServerPlayback; selection: Selection; title: string; episode?: string; back?: () => boolean; backToHome?: boolean;
  live?: { full: boolean; exitFullscreen: () => void; guide: ReactNode };
}) {
  const ref = useRef<HTMLDivElement>(null);
  const video = useRef<HTMLVideoElement>(null);
  const adapter = useMemo(() => isTv ? undefined : browserPlayer(() => video.current), []);
  const browserVideo = !isTv && <video ref={video} playsInline aria-label={title + ' video'} />;
  const [expanded, setExpanded] = useState(false);
  const standaloneLive = selection.kind === 'live' && !live;
  const full = live?.full ?? (standaloneLive || expanded);
  const [options, setOptions] = useState(false);
  const navigatePlayback = usePlaybackFocus();
  const source = useMemo(() => playback.source(selection), [playback, selection.kind, selection.id, selection.kind === 'series' ? selection.season : '', selection.kind === 'series' ? selection.episode : '', selection.kind === 'catchup' ? selection.date : '', selection.kind === 'catchup' ? selection.program : '']);
  const player = usePlayback(selection.kind === 'live' ? 'live' : 'video', selection.id, ref, full, 0, undefined, source, adapter);
  const state = player?.state;
  const send = player?.send;
  const fullscreenButton = useRef<HTMLButtonElement>(null);
  const settingsButton = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    if (live && full) fullscreenButton.current?.focus({ preventScroll: true });
  }, [!!live, full]);
  function toggle() {
    if (live) live.exitFullscreen();
    else if (standaloneLive) back?.();
    else setExpanded(!expanded);
  }
  useBackLayer(options || (full && !backToHome && !standaloneLive), () => {
    if (options) {
      setOptions(false);
      settingsButton.current?.focus();
    }
    else toggle();
  });
  const play = state?.playWhenReady && state.status !== 'error' && state.status !== 'ended';
  const controls = <div className="playback-controls" data-focus-zone>
    <IconButton label={play ? 'Pause' : 'Play'} onClick={() => send?.({ type: play ? 'pause' : 'play' })}>{play ? <Pause /> : <Play />}</IconButton>
    <Button aria-label="Back 10 seconds" disabled={!state?.seekable} onClick={() => send?.({ type: 'seekBy', value: -10000 })}><RotateCcw /></Button>
    <Button aria-label="Forward 10 seconds" disabled={!state?.seekable} onClick={() => send?.({ type: 'seekBy', value: 10000 })}><RotateCw /></Button>
    <span className="playback-time">{clock((state?.positionMs ?? 0) / 1000)} / {clock((state?.durationMs ?? 0) / 1000)}</span>
    <IconButton label={state?.muted ? 'Unmute' : 'Mute'} onClick={() => send?.({ type: 'setMute', value: !state?.muted })}>{state?.muted ? <VolumeX /> : <Volume2 />}</IconButton>
    <IconButton ref={settingsButton} label="Playback settings" aria-expanded={options} onClick={() => setOptions(value => !value)}><Settings /></IconButton>
    <IconButton ref={fullscreenButton} label={full ? 'Exit fullscreen' : 'Fullscreen'} onClick={toggle}>{full ? <Minimize /> : <Maximize />}</IconButton>
  </div>;
  const tracks = options && state && <div className="tv-player-options" data-focus-zone>
    <label>Audio<select aria-label="Audio track" value={state.audio.find(track => track.selected)?.id ?? ''} onChange={event => send?.({ type: 'selectAudioTrack', id: event.target.value || null })}><option value="">Auto</option>{state.audio.map(track => <option key={track.id} value={track.id}>{track.label}</option>)}</select></label>
    <label>Subtitles<select aria-label="Subtitle track" value={state.subtitles.find(track => track.selected)?.id ?? ''} onChange={event => send?.({ type: 'selectSubtitleTrack', id: event.target.value || null })}><option value="">Off</option>{state.subtitles.map(track => <option key={track.id} value={track.id}>{track.label}</option>)}</select></label>
  </div>;
  const failed = !state || state.status === 'error';
  const retry = <Button onClick={() => send?.({ type: 'retry' })}>Retry</Button>;
  const status = failed ? <div className="tv-status" role="alert">{state?.error ?? 'Playback unavailable'} {(!live || full) && retry}</div>
    : ['loading', 'buffering'].includes(state.status) ? <div className="tv-status" role="status">Opening stream…</div> : null;
  return live ? <><div ref={ref} onKeyDown={navigatePlayback} className={'live-video native-video ' + (full ? 'tv-fullscreen' : '')}>
    {browserVideo}<span className="live-badge">LIVE</span>{status}{full && <>{tracks}{controls}</>}</div>
    <div className="live-title"><h2>{title}</h2>{!full && failed && retry}{!full && !isTv && !failed && <div className="actions"><IconButton label={play ? 'Pause' : 'Play'} onClick={() => send?.({ type: play ? 'pause' : 'play' })}>{play ? <Pause /> : <Play />}</IconButton><IconButton label={state?.muted ? 'Unmute' : 'Mute'} onClick={() => { send?.({ type: 'setMute', value: !state?.muted }); if (state?.muted && !play) send?.({ type: 'play' }); }}>{state?.muted ? <VolumeX /> : <Volume2 />}</IconButton></div>}</div>
    {state?.status !== 'loading' && live.guide}</>
    : <div onKeyDown={navigatePlayback} className={'player video ' + (full ? 'tv-fullscreen' : '')}><header><h1><IconButton label="Back" onClick={back}><ChevronLeft /></IconButton>{title} {episode && <span>{episode}</span>}</h1></header>
      <div className="player-content"><div ref={ref} className="video-surface native-video">{browserVideo}{status}</div></div>
      <footer><input className="seek" type="range" aria-label="Playback position" min={0} max={state?.durationMs || 1} step="any" value={state?.positionMs ?? 0} disabled={!state?.seekable}
        onKeyDown={event => { if (['ArrowLeft', 'ArrowRight'].includes(event.key)) { event.preventDefault(); send?.({ type: 'seekBy', value: event.key === 'ArrowLeft' ? -5000 : 5000 }); } }}
        onChange={event => send?.({ type: 'seekTo', value: Number(event.target.value) })} />{controls}{tracks}</footer></div>;
}
