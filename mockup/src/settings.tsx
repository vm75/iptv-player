import { useState, type FormEvent } from 'react';
import { ArrowDown, Check, Edit3, MoreHorizontal, Play } from 'lucide-react';
import { getMedia, groups, sections, type Section } from './catalog';
import { matches, type Modal, useSession } from './session';
import { emptyProfile, toggle, type DownloadStatus } from './store';
import { Button, Dialog, Empty, Filter, Heading, IconButton, Meter, Row, Tabs } from './ui';

export function ManageCategories() {
  const { profile, updateProfile } = useSession();
  const [section, setSection] = useState<Section>('Live TV');
  const [text, setText] = useState('');
  const group = groups[section];
  const names = section === 'Live TV' ? ['News', 'Sports', 'Adult', 'Religion', 'Shopping', ...group.values.slice(2).map(([name]) => name)] : [...group.values, ...group.extra].map(([name]) => name);
  return <div className="list-page category-page"><Heading title="Manage Categories" subtitle="Show or hide categories from navigation and search." />
    <Tabs options={sections} value={section} change={value => setSection(value as Section)} /><Filter label="Filter categories..." value={text} change={setText} />
    <div className="rows">{[group.all, 'Favorites', ...names].filter(name => matches(name, text)).map(name => {
      const fixed = name === group.all || name === 'Favorites';
      const visible = !profile.excluded[section].includes(name);
      return <Row key={name} title={name} detail={name === group.all ? 'Always shown' : visible ? 'Visible' : 'Excluded'} trailing={
        <button disabled={fixed} className="category-check" aria-label={`Show ${name}`} aria-pressed={visible} onClick={() => updateProfile(current => ({ ...current, excluded: { ...current.excluded, [section]: toggle(current.excluded[section], name) } }))}>{visible ? <Check size={18} /> : '□'}</button>
      } />;
    })}</div>
  </div>;
}

export function Profiles() {
  const { state, setModal, setState } = useSession();
  return <div className="list-page"><Heading title="Profiles" subtitle="Manage IPTV profiles, favorites and history per profile."><Button primary onClick={() => setModal({ type: 'profile' })}>+ Add Profile</Button></Heading>
    <div className="rows">{state.profiles.map((profile, index) => <Row key={index} title={profile.name} open={() => setState(current => ({ ...current, active: index }))} detail={index === state.active ? 'Active · Last used now' : index === 2 ? 'Last used 1 week ago' : 'Last used 2 days ago'}
      trailing={<IconButton label={`Edit ${profile.name}`} onClick={() => setModal({ type: 'profile', index })}><Edit3 /></IconButton>} />)}</div>
  </div>;
}

const settingsTabs = ['General', 'Playback', 'Appearance', 'YouTube', 'UI & Behavior', 'Data & Cache', 'Categories', 'Shortcuts', 'Advanced', 'About'];
export function SettingsPage() {
  const { route, go, state, setState, setModal } = useSession();
  const tab = route[1] ?? 'General';
  const setting = (name: string, options: string[]) => <div className="setting-row" key={name}><label htmlFor={name}>{name}</label>
    <select id={name} value={state.settings[name] ?? options[0]} onChange={event => setState(current => ({ ...current, settings: { ...current.settings, [name]: event.target.value } }))}>{options.map(option => <option key={option}>{option}</option>)}</select></div>;
  const flip = (label: string, value: boolean, change: () => void) => <div className="setting-row compact"><span>{label}</span><Button className={value ? 'accent' : ''} role="switch" aria-checked={value} aria-label={label} onClick={change}>● &nbsp;{value ? 'On' : 'Off'}</Button></div>;
  const toggleSetting = (label: string) => flip(label, state.settings[label] !== 'Off', () =>
    setState(current => ({ ...current, settings: { ...current.settings, [label]: current.settings[label] === 'Off' ? 'On' : 'Off' } })));
  return <><Heading title="Settings" /><div className="settings-layout">
    <aside className="panel settings-nav">{settingsTabs.map(name => <Button primary={tab === name} key={name} onClick={() => go(name === 'General' ? 'settings' : `settings/${name}`)}>{name}</Button>)}</aside>
    <section className="panel settings-main"><h2>{tab}</h2>
      {tab === 'General' && <>{setting('Default profile', state.profiles.map(profile => profile.name))}{setting('Language', ['English', 'Spanish', 'French'])}{setting('Startup screen', ['Home', 'Live TV', 'Movies', 'YouTube'])}{toggleSetting('Auto connect to portal')}{toggleSetting('Remember last playback position')}</>}
      {tab === 'YouTube' && <><p className="muted">One Google account for YouTube subscriptions on this server.</p><div className="account-box"><span className="avatar">G</span><div><strong>Google account</strong><small>{state.google ? 'viewer@example.com' : 'No account connected'}</small><small className={state.google ? 'good' : 'muted'}>● {state.google ? 'Connected' : 'Disconnected'}</small></div>
        <Button onClick={() => state.google ? setState(current => ({ ...current, google: false })) : setModal({ type: 'google' })}>{state.google ? 'Disconnect' : 'Connect Google'}</Button></div>
        <div className="setting-block"><div><h3>Subscriptions</h3><p className="muted">{state.google ? `42 channels · Last synced ${state.synced}` : 'Connect an account to sync subscriptions'}</p></div><Button disabled={!state.google} onClick={() => setState(current => ({ ...current, synced: `at ${new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}` }))}>Sync now</Button></div>
        <div className="setting-block vertical"><h3>Home integration</h3>{flip('Include YouTube in Continue Watching', state.includeContinue, () => setState(current => ({ ...current, includeContinue: !current.includeContinue })))}{flip('Include YouTube in Watch Next', state.includeNext, () => setState(current => ({ ...current, includeNext: !current.includeNext })))}</div>
        <p className="footnote">Watch progress is stored by Media Player, not imported from YouTube.</p><p className="footnote">Phone pairing is managed separately on each TV.</p></>}
      {tab === 'Categories' && <div className="setting-row"><span>Choose which categories appear in browsing and search.</span><Button onClick={() => go('categories')}>Manage Categories</Button></div>}
      {tab === 'Playback' && <>{setting('Preferred quality', ['Auto', '1080p', '720p'])}{toggleSetting('Remember last playback position')}</>}
      {tab === 'Appearance' && setting('Theme', ['Dark', 'System'])}
      {tab === 'UI & Behavior' && <Button onClick={() => go('profiles')}>Manage profiles</Button>}
      {tab === 'Data & Cache' && <Button onClick={() => go('history')}>View Watch History</Button>}
      {tab === 'Shortcuts' && <p>Use arrow keys to move focus, Enter to select, and Escape to go back.</p>}
      {tab === 'Advanced' && <Button onClick={() => go('portals')}>Manage portals</Button>}
      {tab === 'About' && <p>IPTV Desktop · Interactive prototype</p>}
    </section>
  </div></>;
}

export function Portals() {
  const { state, setState, setModal } = useSession();
  const [menu, setMenu] = useState(-1);
  return <div className="list-page"><Heading title="Portals" subtitle="Manage IPTV portals (Stalker / Ministra)."><Button primary onClick={() => setModal({ type: 'portal' })}>+ Add Portal</Button></Heading>
    <div className="portal-list">{state.portals.map((portal, index) => <div className="panel portal" key={index}>
      <div><h2>{portal.name}</h2><p className="muted">{portal.url}</p><small className={state.portal === index ? 'good' : 'muted'}>● {state.portal === index ? 'Connected' : 'Disconnected'}</small></div>
      <div className="tools">{menu === index && <Button onClick={() => { setState(current => ({ ...current, portal: current.portal === index ? -1 : index })); setMenu(-1); }}>{state.portal === index ? 'Disconnect' : 'Connect'}</Button>}
        <IconButton label={`Edit ${portal.name}`} onClick={() => setModal({ type: 'portal', index })}><Edit3 /></IconButton>
        <IconButton label={`Actions for ${portal.name}`} onClick={() => setMenu(menu === index ? -1 : index)}><MoreHorizontal /></IconButton></div>
    </div>)}</div>
  </div>;
}

const statusTabs = ['All', 'Active', 'Completed', 'Queued', 'Failed / paused'];
export function Downloads() {
  const { state, setState, start } = useSession();
  const [tab, setTab] = useState('All');
  const items = state.downloads.filter(item => tab === 'All' || (tab === 'Active' ? item.status === 'Downloading' : tab === 'Failed / paused' ? ['Failed', 'Paused'].includes(item.status) : item.status === tab));
  const next: Partial<Record<DownloadStatus, DownloadStatus>> = { Downloading: 'Paused', Failed: 'Downloading', Paused: 'Downloading' };
  return <div className="downloads-page"><Heading title="Downloads" subtitle="Downloads are saved on the media server and available on your devices." />
    <div className="panel storage"><header><strong>Server storage</strong><strong>240 GB free of 1 TB</strong></header><Meter value={.76} /><small>Server volume · Shared library</small></div>
    <Tabs options={statusTabs.map((name, index): [string, string] => [name, index === 4 ? name : `${name} (${state.downloads.filter(item => index === 0 || item.status === (index === 1 ? 'Downloading' : name)).length})`])} value={tab} change={setTab} />
    <div className="panel download-list">{items.length ? items.map(item => <div className="download-row" key={item.id}>
      <span className="download-icon"><ArrowDown /></span><div><strong>{getMedia(item.mediaId).title}</strong><small>{item.detail}</small></div>
      <div><span className="accent">{item.status}</span><Meter value={item.percent / 100} /><small>{item.size}</small></div>
      <Button onClick={() => {
        if (item.status === 'Completed') { start(getMedia(item.mediaId)); return; }
        setState(current => ({ ...current, downloads: item.status === 'Queued' ? current.downloads.filter(entry => entry.id !== item.id) : current.downloads.map(entry => entry.id === item.id ? { ...entry, status: next[item.status] ?? item.status } : entry) }));
      }}>{({ Downloading: 'Ⅱ Pause', Completed: '▶ Play', Queued: '× Cancel', Failed: '⟳ Retry', Paused: '▶ Resume' })[item.status]}</Button>
    </div>) : <Empty>No downloads in this view</Empty>}</div>
  </div>;
}

export function ModalView({ modal }: { modal: Modal }) {
  const { profile, updateProfile, setModal, state, setState, download } = useSession();
  const [query, setQuery] = useState('');
  const [hidden, setHidden] = useState(modal.type === 'categories' ? profile.excluded[modal.section] : []);
  const [skip, setSkip] = useState(true);
  const [name, setName] = useState(modal.type === 'profile' && modal.index !== undefined ? state.profiles[modal.index].name : modal.type === 'portal' && modal.index !== undefined ? state.portals[modal.index].name : '');
  const [url, setUrl] = useState(modal.type === 'portal' && modal.index !== undefined ? state.portals[modal.index].url : '');
  const close = () => setModal(null);
  const footer = (label: string, action: () => void) => <footer><Button onClick={close}>Cancel</Button><Button primary onClick={action}>{label}</Button></footer>;
  if (modal.type === 'categories') {
    const { section } = modal;
    const group = groups[section];
    const names = (section === 'Live TV' ? [...group.values.slice(0, 6), ...group.extra, ...group.values.slice(6)] : [...group.values, ...group.extra]).map(([value]) => value);
    return <Dialog title="Manage categories" className="category-dialog" close={close}>
      <p className="muted">{section} · Choose which categories appear in browsing and search.</p>
      <Filter label="Filter categories..." value={query} change={setQuery} /><p className="muted">All categories and Favorites are always visible.</p>
      <div className="checkbox-list">{names.filter(value => matches(value, query)).map(value => <label key={value}><input type="checkbox" checked={!hidden.includes(value)} onChange={() => setHidden(toggle(hidden, value))} />{value}<small className={hidden.includes(value) ? 'muted' : 'good'}>{hidden.includes(value) ? 'Excluded' : 'Visible'}</small></label>)}</div>
      {footer('Apply changes', () => { updateProfile(current => ({ ...current, excluded: { ...current.excluded, [section]: hidden } })); close(); })}
    </Dialog>;
  }
  if (modal.type === 'download') {
    const item = getMedia(modal.id);
    return <Dialog title="Download season" className="download-dialog" close={close}>
      <h3>{item.title} · Season {modal.season}</h3><p className="muted">{modal.season % 2 ? 8 : 9} episodes · Estimated 14.2 GB</p>
      <div className="dialog-box"><label><input type="checkbox" checked={skip} onChange={event => setSkip(event.target.checked)} /> Skip episodes already downloaded</label><p className="muted">Save to media server · Shared library</p></div>
      <p className="muted">Downloads continue even when this client is closed.</p>
      {footer('Start download', () => { download(item, `${item.id}-s${modal.season}`, `Season ${modal.season} · ${modal.season % 2 ? 8 : 9} episodes${skip ? '' : ' · Redownload all'}`); close(); })}
    </Dialog>;
  }
  if (modal.type === 'google') return <Dialog title="Connect YouTube" className="google-dialog" close={close}>
    <p>Sign in with one Google account to load your subscriptions.</p><p className="muted">Your watch progress and favorites are stored by Media Player.<br />Google sign-in opens in your browser or on your phone.</p>
    <div className="dialog-box"><strong>Read YouTube subscriptions and video information</strong><small>No Google password is entered in Media Player.</small></div>
    {footer('Connect Google', () => { setState(current => ({ ...current, google: true, synced: 'just now' })); close(); })}
  </Dialog>;
  const editing = modal.index !== undefined;
  const isProfile = modal.type === 'profile';
  function submit(event: FormEvent) {
    event.preventDefault();
    if (!name.trim() || (!isProfile && !url.trim())) return;
    const index = modal.type === 'profile' || modal.type === 'portal' ? modal.index : undefined;
    setState(current => isProfile ? { ...current, profiles: index === undefined ? [...current.profiles, emptyProfile(name.trim())] : current.profiles.map((entry, i) => i === index ? { ...entry, name: name.trim() } : entry) }
      : { ...current, portals: index === undefined ? [...current.portals, { name: name.trim(), url: url.trim() }] : current.portals.map((entry, i) => i === index ? { name: name.trim(), url: url.trim() } : entry) });
    close();
  }
  return <Dialog title={`${editing ? 'Edit' : 'Add'} ${isProfile ? 'profile' : 'portal'}`} close={close}>
    <form className="editor" onSubmit={submit}><label>Name<input required value={name} onChange={event => setName(event.target.value)} /></label>
      {!isProfile && <label>Portal URL<input required type="url" value={url} onChange={event => setUrl(event.target.value)} /></label>}
      <footer><Button onClick={close}>Cancel</Button><Button primary type="submit">Save</Button></footer>
    </form>
  </Dialog>;
}
