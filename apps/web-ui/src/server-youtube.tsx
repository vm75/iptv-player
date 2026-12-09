import { useEffect, useRef, useState } from 'react';
import { ListVideo } from 'lucide-react';
import type { ServerApi, YouTubeChannel, YouTubeVideo, YouTubeStatus, YouTubePreferences, YouTubeSegment, YouTubePage } from './server-api';
import type { SavedGrant, ServerBridge } from './server-bridge';
import { Button, Card, Dialog, Empty, Filter, Heading } from './ui';
import { useBackLayer } from './navigation';
import { clock } from './catalog';

type Props = { api: ServerApi; bridge: ServerBridge; grant: SavedGrant; play?: (video: YouTubeVideo) => void };
const categories: Record<string, string> = {
  sponsor: 'Sponsors', selfpromo: 'Self-promotion', interaction: 'Interaction reminders',
  intro: 'Intro', outro: 'Outro', preview: 'Preview / recap', music_offtopic: 'Non-music sections', filler: 'Filler',
};
const message = (e: unknown) => e instanceof Error ? e.message : 'YouTube operation failed';
const matches = (value: string, filter: string) => value.toLowerCase().includes(filter.trim().toLowerCase());
const byDate = (a: YouTubeVideo, b: YouTubeVideo) => b.published.localeCompare(a.published);

export function useNativeYouTube(bridge: ServerBridge) {
  const [enabled,setEnabled] = useState(false);
  useEffect(() => {
    let active = true;
    setEnabled(false);
    void bridge.youtubeNativeAvailable?.().then(value => { if (active) setEnabled(value === true); }).catch(() => {});
    return () => { active = false; };
  }, [bridge]);
  return enabled;
}
function useStatus(api: ServerApi) {
  const [value, setValue] = useState<YouTubeStatus>();
  const [error, setError] = useState('');
  const generation = useRef(0);
  async function refresh() {
    const id = ++generation.current;
    try {
      const result = await api.youtubeStatus();
      if (id === generation.current) { setValue(result); setError(''); }
    } catch (e) {
      if (id === generation.current) { setValue(undefined); setError(message(e)); }
    }
  }
  useEffect(() => {
    void refresh();
    const onFocus = () => void refresh();
    window.addEventListener('focus', onFocus);
    return () => { generation.current++; window.removeEventListener('focus', onFocus); };
  }, [api]);
  return { value, error, refresh };
}

export function YouTubeSettings({ api, bridge, grant }: Props) {
  const status = useStatus(api);
  const native = useNativeYouTube(bridge);
  const embedded = bridge.platform === 'browser' && !!status.value?.embed_origin;
  const internal = native || embedded;
  const [prefs, setPrefs] = useState<YouTubePreferences>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const [authorization, setAuthorization] = useState<{ url: string; until: number }>();
  const [consent, setConsent] = useState(false);
  useBackLayer(consent, () => setConsent(false));
  useEffect(() => {
    let active = true;
    void api.youtubePreferences().then(p => { if (active) setPrefs(p); }, e => { if (active) setError(message(e)); });
    return () => { active = false; };
  }, [api]);
  useEffect(() => {
    if (!authorization) return;
    if (status.value?.connected) { setAuthorization(undefined); return; }
    const timer = window.setInterval(() => {
      if (Date.now() >= authorization.until) {
        setAuthorization(undefined); setNotice('Authorization link expired. Connect again.');
      } else void status.refresh();
    }, 4000);
    return () => window.clearInterval(timer);
  }, [authorization, status.value?.connected, api]);
  async function connect() {
    setConsent(false); setBusy(true); setError(''); setNotice('');
    try {
      const result = await api.youtubeConnect();
      setAuthorization({ url: result.url, until: Date.now() + result.expires_seconds * 1000 });
    } catch (e) { setError(message(e)); }
    finally { setBusy(false); }
  }
  async function disconnect() {
    setBusy(true); setError(''); setNotice('');
    try {
      const result = await api.youtubeDisconnect();
      setAuthorization(undefined);
      setNotice(result.revoked ? 'Disconnected. Stored Google credentials deleted.' : 'Local credentials deleted. Revoke access in Google account settings as well.');
      await status.refresh();
    } catch (e) { setError(message(e)); }
    finally { setBusy(false); }
  }
  async function toggle(category: string) {
    if (!prefs) return;
    setBusy(true); setError('');
    const next = prefs.categories.includes(category) ? prefs.categories.filter(c => c !== category) : [...prefs.categories, category];
    try { setPrefs(await api.setYouTubePreferences({ ...prefs, categories: next })); }
    catch (e) { setError(message(e)); }
    finally { setBusy(false); }
  }
  return <>
    <p className="muted">One Google account for YouTube subscriptions on this server. Access is limited to the administrator-designated owner connection.</p>
    <div className="account-box"><span className="avatar">G</span><div><strong>Google account</strong>
      <small>{status.value?.connected ? 'Google authorization saved' : status.value?.configured ? 'No account connected' : status.value ? 'Not configured for this connection' : 'Checking account…'}</small>
      <small className={status.value?.connected ? 'good' : 'muted'}>{status.value?.connected ? '● Authorized locally' : '● Disconnected'}</small></div>
      <Button disabled={busy || !status.value?.configured} onClick={() => status.value?.connected ? void disconnect() : setConsent(true)}>{status.value?.connected ? 'Disconnect' : 'Connect Google'}</Button>
    </div>
    {authorization && <div className="setting-block vertical">
      <h3>Complete Google authorization</h3><p>Open this private, single-use link in a full browser within 10 minutes. Do not share it.</p>
      {bridge.platform === 'browser' ? <a className="button selected" href={authorization.url} target="_blank" rel="noreferrer noopener">Open Google sign-in</a>
        : <><p style={{ overflowWrap: 'anywhere', userSelect: 'all' }}>{authorization.url}</p><Button onClick={() => void bridge.openExternal(grant.id, authorization.url).catch(e => setError(message(e)))}>Open sign-in in browser</Button></>}
      <Button onClick={() => void status.refresh()}>Check connection</Button>
    </div>}
    {status.error && <p role="alert">{status.error} <Button onClick={() => void status.refresh()}>Retry</Button></p>}
    {error && <p role="alert">{error}</p>}{notice && <p role="status">{notice}</p>}
    <div className="setting-block"><div><h3>Subscriptions</h3><p className="muted">Loaded on demand from YouTube. No fake sync count.</p></div>
      <Button disabled={busy || !status.value?.configured} onClick={() => void status.refresh()}>Refresh account</Button></div>
    <div className="setting-block vertical"><h3>Home integration</h3>
      <label><input type="checkbox" disabled={!prefs || busy || (!prefs.include_resume && (!internal || !status.value?.connected))} checked={prefs?.include_resume ?? false} onChange={() => {
        if (!prefs) return;
        setBusy(true); setError('');
        void api.setYouTubePreferences({ ...prefs, include_resume: !prefs.include_resume }).then(setPrefs, e => setError(message(e))).finally(() => setBusy(false));
      }} /> Include YouTube in Continue Watching</label>
      <label><input type="checkbox" disabled={!prefs || busy} checked={prefs?.include_next ?? false} onChange={() => {
        if (!prefs) return;
        setBusy(true); setError('');
        void api.setYouTubePreferences({ ...prefs, include_next: !prefs.include_next }).then(setPrefs, e => setError(message(e))).finally(() => setBusy(false));
      }} /> Include YouTube in Watch Next</label>
      <p className="muted">{internal ? 'Enable Continue Watching to store playback position for this profile on your server (up to 30 days). Turning it off clears saved positions.' : 'Manually added videos appear in Watch Next. Official playback handoff cannot report progress.'}</p>
    </div>
    <div className="setting-block vertical"><h3>SponsorBlock</h3>
      <p className="muted">{native ? 'Selected categories automatically skip in experimental Android playback. Undo is available. Official playback is unchanged.' : embedded ? 'Browser playback uses the official player. Install SponsorBlock separately in your browser; these categories apply to experimental Android playback only.' : 'Optional community segment metadata. Automatic skipping and undo are unavailable on official YouTube playback.'}</p>
      {Object.entries(categories).map(([key, label]) => <label key={key}><input type="checkbox" disabled={!prefs || busy} checked={prefs?.categories.includes(key) ?? false} onChange={() => void toggle(key)} /> {label}</label>)}
    </div>
    <p className="footnote">Phone pairing and TV codes are managed in the official YouTube app, not Media Player.</p>
    <p className="footnote">Read-only YouTube access. Google tokens are encrypted on the server. No Google password or Google playback history is collected. Optional local resume checkpoints are stored for up to 30 days and cleared when disabled or disconnected. Disconnect removes local Google credentials; it does not delete YouTube data. Manage authorization at security.google.com/settings/security/permissions. YouTube Terms: youtube.com/t/terms. Google Privacy Policy: policies.google.com/privacy. Contact your server administrator for data deletion or privacy questions.</p>
    {consent && <Dialog title="Connect YouTube" className="google-dialog" close={() => setConsent(false)}>
      <p>Authorize read-only access to your YouTube subscriptions and video information for this owner connection.</p>
      <p className="muted">Google sign-in opens in a full browser. Media Player stores an encrypted refresh token. No Google password is entered here.</p>
      <p className="muted">By continuing you agree to the YouTube Terms (youtube.com/t/terms) and acknowledge the privacy information above.</p>
      <footer><Button onClick={() => setConsent(false)}>Cancel</Button><Button primary onClick={() => void connect()}>Connect Google</Button></footer>
    </Dialog>}
  </>;
}

function usePage<T extends { id: string }>(key: string, enabled: boolean, load: (page?: string) => Promise<YouTubePage<T>>) {
  const [state, setState] = useState<{ key: string; items: T[]; next?: string | null; loading: boolean; error?: string; partial?: boolean }>({ key, items: [], loading: enabled });
  const generation = useRef(0);
  const loader = useRef(load); loader.current = load;
  async function fetchPage(more = false) {
    if (!enabled || (more && (!state.next || state.loading))) return;
    const id = ++generation.current;
    const token = more ? state.next ?? undefined : undefined;
    setState(old => ({ key, items: more && old.key === key ? old.items : [], loading: true }));
    try {
      const result = await loader.current(token);
      if (generation.current !== id) return;
      setState(old => {
        const merged = new Map((more && old.key === key ? old.items : []).map(item => [item.id, item]));
        for (const item of result.items) merged.set(item.id, item);
        return { key, items: [...merged.values()], next: result.next, loading: false, partial: result.partial || (more && old.partial) };
      });
    } catch (e) {
      if (generation.current === id) setState(old => ({ ...old, next: token, loading: false, error: message(e) }));
    }
  }
  useEffect(() => {
    if (enabled) void fetchPage();
    else setState({ key, items: [], loading: false });
    return () => { generation.current++; };
  }, [key, enabled]);
  const current: typeof state = state.key === key && enabled ? state : { key, items: [], loading: enabled };
  return { ...current, fetchPage };
}

export function ServerYouTube({ api, bridge, grant, settings, play }: Props & { settings: () => void }) {
  const status = useStatus(api);
  const connected = status.value?.connected === true;
  const [channel, setChannel] = useState<YouTubeChannel>();
  const [filter, setFilter] = useState('');
  const [channelFilter, setChannelFilter] = useState('');
  const [search, setSearch] = useState('');
  const [query, setQuery] = useState('');
  const [oldest, setOldest] = useState(false);
  const [selected, setSelected] = useState<YouTubeVideo>();
  const [pair, setPair] = useState(false);
  useBackLayer(pair, () => setPair(false));
  useBackLayer(!!selected, () => setSelected(undefined));
  const subs = usePage('subscriptions', connected, page => api.youtubeSubscriptions(page));
  const videos = usePage((channel?.id ?? '') + ':' + query, connected, page => api.youtubeVideos(channel?.id, query, page));
  const filtered = videos.items.filter(v => matches(v.title, filter)).sort((a,b) => oldest ? -byDate(a,b) : byDate(a,b));
  const refresh = () => { void subs.fetchPage(); void videos.fetchPage(); };
  return <>
    <Heading title="YouTube"><Filter label="Filter videos..." value={filter} change={setFilter} />
      <Button onClick={() => setPair(true)}>Link with TV code</Button><Button onClick={settings}>Account</Button></Heading>
    {status.error && <p role="alert">{status.error} <Button onClick={() => void status.refresh()}>Retry</Button></p>}
    {!status.value ? (!status.error && <p role="status">Checking YouTube account…</p>) : !connected ?
      <section className="panel connection-empty"><h2>Connect YouTube</h2>
        <p>{status.value.configured ? 'Sign in with one Google account to load your subscriptions.' : 'YouTube must be configured on the server for this owner connection.'}</p>
        <Button primary onClick={settings}>YouTube Settings</Button></section> :
      <div className="youtube-layout"><aside className="panel subscriptions"><h3>Subscriptions ({subs.items.length}{subs.next ? '+' : ''})</h3>
        <Filter label="Filter channels..." value={channelFilter} change={setChannelFilter} />
        <Button primary={!channel} onClick={() => setChannel(undefined)}><span className="monogram"><ListVideo /></span><strong>All subscriptions</strong></Button>
        {subs.items.filter(c => matches(c.title, channelFilter)).map(c => <Button key={c.id} primary={channel?.id === c.id} onClick={() => setChannel(c)}>
          <span className="monogram">{c.title[0]}</span><strong>{c.title}</strong></Button>)}
        {subs.loading && <p role="status">Loading subscriptions…</p>}{subs.error && <p role="alert">{subs.error}</p>}
        {subs.next && <Button disabled={subs.loading} onClick={() => void subs.fetchPage(true)}>More channels</Button>}
        {subs.error && <Button onClick={() => void subs.fetchPage()}>Retry subscriptions</Button>}
      </aside><section className="youtube-feed"><div className="feed-title">
        {channel && <span className="avatar">{channel.title[0]}</span>}<div><h2>{channel?.title ?? 'All subscriptions'}</h2>
        <small>{query ? 'YouTube search results' : channel ? 'Channel uploads' : 'Latest uploads from up to 10 subscriptions per page'}</small></div>
        <Button onClick={refresh}>Refresh</Button></div>
        <div className="feed-controls"><form onSubmit={e => { e.preventDefault(); setQuery(search.trim()); }}>
          <input type="search" aria-label="Search YouTube" value={search} maxLength={200} onChange={e => setSearch(e.target.value)} placeholder="Search YouTube..." />
          <Button type="submit">Search</Button>{query && <Button onClick={() => { setQuery(''); setSearch(''); }}>Clear search</Button>}
        </form><select aria-label="Sort videos" value={oldest ? 'old' : 'new'} onChange={e => setOldest(e.target.value === 'old')}><option value="new">Newest first</option><option value="old">Oldest first</option></select></div>
        {videos.loading && <p role="status">Loading videos…</p>}
        {videos.error && <p role="alert">{videos.error} <Button onClick={() => void videos.fetchPage()}>Retry videos</Button></p>}
        {videos.partial && <p role="status">Some channel uploads could not be loaded. Refresh to retry.</p>}
        {filtered.length ? <div className="video-grid">{filtered.map(v => <Card key={v.id} item={{
          id: 'youtube:' + v.id, title: v.title, category: v.channel, kind: 'YouTube', color: '#374958',
          meta: v.channel, artwork: v.artwork ? (bridge.platform === 'android' ? '/artwork?' + new URLSearchParams({ grant: grant.id, url: v.artwork }) : v.artwork) : undefined,
        }} open={() => setSelected(v)} caption={v.channel} />)}</div> : !videos.loading && !videos.error && <Empty>No videos found</Empty>}
        {videos.next && <div className="show-more"><Button disabled={videos.loading} onClick={() => void videos.fetchPage(true)}>Show more videos</Button></div>}
      </section></div>}
    {pair && <Dialog title="Link with TV code" close={() => setPair(false)}><p>Media Player is not a supported YouTube TV-code receiver.</p>
      <p className="muted">Use Settings → Link with TV code in the official YouTube TV app. No phone is linked to Media Player.</p>
      <footer><Button primary onClick={() => setPair(false)}>Done</Button></footer></Dialog>}
    {selected && connected && <VideoDetails key={selected.id} api={api} bridge={bridge} grant={grant} video={selected} close={() => setSelected(undefined)} play={play} />}
  </>;
}

export function VideoDetails({ api, bridge, grant, video, close, queued = false, queueChanged, play }: Props & { video: YouTubeVideo; close: () => void; queued?: boolean; queueChanged?: () => void }) {
  const native = useNativeYouTube(bridge);
  const status = useStatus(api);
  const embedded = bridge.platform === 'browser' && !!status.value?.embed_origin;
  const internal = native || embedded;
  const [segments, setSegments] = useState<YouTubeSegment[]>();
  const [inQueue, setInQueue] = useState(queued);
  const [queueBusy, setQueueBusy] = useState(false);
  const [queueNotice, setQueueNotice] = useState('');
  const [error, setError] = useState('');
  const [segmentError, setSegmentError] = useState('');
  const [loading, setLoading] = useState(false);
  async function lookup() {
    setLoading(true); setSegmentError('');
    try {
      const prefs = await api.youtubePreferences();
      if (!prefs.categories.length) { setSegmentError('Select SponsorBlock categories in YouTube Settings first.'); return; }
      const result = await api.youtubeSegments(video.id);
      setSegments(result.segments.filter(s => prefs.categories.includes(s.category)));
    } catch { setSegmentError('Community segment metadata unavailable. Playback is unaffected.'); }
    finally { setLoading(false); }
  }
  return <Dialog title={video.title} close={close}><p>{video.channel} · YouTube</p>
    <p className="muted">{native ? 'Experimental internal Android playback is available. Official YouTube is also available as a fallback.' : embedded ? 'Play in the official embedded YouTube player and optionally save your position.' : 'Playback opens the official YouTube app or website. Media Player cannot monitor or control it.'}</p>
    <div className="setting-block vertical"><h3>SponsorBlock</h3><p className="muted">{native ? 'Selected categories skip during experimental native playback.' : embedded ? 'Use a separate browser extension for skipping, if supported.' : 'Community metadata only; automatic skipping and undo are disabled.'}</p>
      <Button disabled={loading} onClick={() => void lookup()}>Look up community segments</Button>
      {segmentError && <p role="status">{segmentError}</p>}
      {segments && (segments.length ? <ul>{segments.map((s,i) => <li key={i}>{categories[s.category]}: {clock(s.segment[0])}–{clock(s.segment[1])}</li>)}</ul> : <p>No selected community segments found.</p>)}
    </div>
    {error && <p role="alert">{error}</p>}
    {queueNotice && <p role="status">{queueNotice}</p>}
    <footer><Button onClick={close}>Back</Button><Button disabled={queueBusy} onClick={() => {
      setQueueBusy(true); setError('');
      void api.setYouTubeQueue(video.id, !inQueue).then(() => {
        setInQueue(!inQueue); setQueueNotice(inQueue ? 'Removed from Watch Next' : 'Added to Media Player Watch Next');
        queueChanged?.();
      }, e => setError(message(e))).finally(() => setQueueBusy(false));
    }}>{inQueue ? 'Remove from Watch Next' : 'Add to Watch Next'}</Button>{internal && play && <Button primary onClick={() => play(video)}>Play internally</Button>}<Button primary={!internal} onClick={() => void bridge.openExternal(grant.id, 'https://www.youtube.com/watch?v=' + encodeURIComponent(video.id)).catch(e => setError(message(e)))}>Play on YouTube</Button></footer>
  </Dialog>;
}
