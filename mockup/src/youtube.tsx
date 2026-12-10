import { useState } from 'react';
import { Heart, Smartphone } from 'lucide-react';
import { subscriptions, videos } from './catalog';
import { useCards } from './library';
import { matches, useSession } from './session';
import { browsePageSize, Button, Empty, Filter, Heading, BrowseLoadMarker } from './ui';

export function YouTube() {
  const { route, go, state, profile, setModal } = useSession();
  const card = useCards();
  const channel = route[1] ?? '';
  const [text, setText] = useState('');
  const [favoritesOnly, setFavoritesOnly] = useState(false);
  const [oldest, setOldest] = useState(false);
  const [pageSize, setPageSize] = useState(browsePageSize);
  const filtered = videos.filter(item => matches(item.title, text) &&
    (!channel || item.category === channel) &&
    (!favoritesOnly || profile.favorites.includes(item.id) || profile.channelFavorites.includes(item.category)));
  if (oldest) filtered.reverse();
  return <><Heading title="YouTube" browseToolbar="results">{state.google && <>
    <Filter label="Search videos..." value={text} change={value => { setText(value); setPageSize(browsePageSize); }} />
    <div className="browse-actions" role="group" aria-label="Video controls">
      <Button primary={favoritesOnly} aria-pressed={favoritesOnly} onClick={() => { setFavoritesOnly(!favoritesOnly); setPageSize(browsePageSize); }}><Heart />Favorites</Button>
      <select aria-label="Sort videos" value={oldest ? 'old' : 'new'} onChange={event => { setOldest(event.target.value === 'old'); setPageSize(browsePageSize); }}>
        <option value="new">Newest first</option><option value="old">Oldest first</option>
      </select>
    </div>
  </>}</Heading>
    {!state.google ? <section className="panel connection-empty"><h2>Connect YouTube</h2><p>Sign in with one Google account to load your subscriptions.</p><Button primary onClick={() => setModal({ type: 'google' })}>Connect Google</Button></section> :
      <div className="browse-layout">
        <aside className="panel categories subscriptions" data-browse-pane="subscriptions"><header><h3>Subscriptions (42)</h3></header>
        {['', ...subscriptions].map(name => <Button key={name} primary={channel === name} aria-pressed={channel === name} onClick={() => { setPageSize(browsePageSize); go(name ? `youtube/${name}` : 'youtube'); }}>
            <strong>{name || 'All subscriptions'}</strong><small>{name ? ({ Veritasium: 3, 'Technology Connections': 2, 'Linus Tech Tips': 5, 'Marques Brownlee': 1, '3Blue1Brown': 1, 'Smarter Every Day': 2, Computerphile: 4, 'Tom Scott': 0 } as Record<string, number>)[name] : 42}</small>
        </Button>)}</aside>
        <section className="youtube-feed" data-browse-pane="results" aria-label="YouTube videos">
        {filtered.length ? <div className="poster-grid video-grid">{filtered.slice(0, pageSize).map(item => card(item, { favorite: true, caption: `${item.category} · ${item.meta}` }))}</div> : <Empty />}
        <BrowseLoadMarker shown={pageSize} total={filtered.length} loadMore={() => setPageSize(current => current + browsePageSize)} />
        </section>
      </div>}
  </>;
}

export function Pair() {
  const { state, setState, go } = useSession();
  return <><Heading title="YouTube / Link with TV code" back={() => go('youtube')} />
    <div className="pair-layout"><section className="panel pair-main"><h2>Watch on your TV</h2><p className="muted">Use the YouTube app on your phone as a remote.</p>
      <ol><li>Open YouTube on your phone.</li><li>Go to Settings → Watch on TV.</li><li>Choose Enter TV code and enter the code below.</li></ol>
      <div className="code-box"><small>EXAMPLE TV CODE</small><strong>{state.code}</strong><small>{state.paired ? 'Phone is connected' : 'Waiting for phone to connect...'}</small></div>
      <p>TV name: Living Room TV</p><p className="muted">Pairing is separate from your Google subscription account.</p>
      <footer><Button onClick={() => setState(current => ({ ...current, paired: false, code: Array.from({ length: 4 }, () => Math.floor(100 + Math.random() * 900)).join(' ') }))}>Regenerate code</Button><Button primary onClick={() => go('youtube')}>Done</Button></footer>
    </section><aside className="panel linked"><h3>Linked devices</h3><p className="muted">{state.paired ? 'Demo phone · Connected' : 'No phones connected'}</p><p className="muted">Paired phones can control playback<br />and add videos to the TV queue.</p><hr />
      <h4>Connection status</h4><p className={state.paired ? 'good' : 'accent'}>● {state.paired ? 'Connected' : 'Waiting for pairing'}</p>
      <Button className="pair-action" onClick={() => setState(current => ({ ...current, paired: !current.paired }))}><Smartphone />{state.paired ? 'Disconnect phone' : 'Simulate phone pairing'}</Button>
      {state.paired && <Button onClick={() => go('youtube-player/light')}>Play phone queue</Button>}
    </aside></div>
  </>;
}
