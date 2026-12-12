import { useCallback, useEffect, useState } from 'react';
import { ChevronDown } from 'lucide-react';
import { useBackLayer } from './navigation';
import type { BrowseSort, ServerKind } from './server-api';
import { Button, Dialog, MaterialIcon } from './ui';

export type BrowsePreferences = {
  list: boolean;
  sort: BrowseSort;
  pinFavorites: boolean;
};

const defaultPreferences: BrowsePreferences = {
  list: false,
  sort: 'name',
  pinFavorites: true,
};

function allowedBrowseSorts(kind: ServerKind): BrowseSort[] {
  return kind === 'live'
    ? ['name', 'name_desc', 'channel_number', 'channel_number_desc']
    : ['name', 'name_desc', 'updated'];
}

function readBrowsePreferences(storageKey: string, kind: ServerKind): BrowsePreferences {
  try {
    const raw = localStorage.getItem(storageKey);
    if (!raw) return defaultPreferences;
    const parsed = JSON.parse(raw) as Partial<BrowsePreferences> | null;
    if (!parsed || typeof parsed !== 'object') return defaultPreferences;
    const options = allowedBrowseSorts(kind);
    return {
      list: typeof parsed.list === 'boolean' ? parsed.list : defaultPreferences.list,
      sort: typeof parsed.sort === 'string' && options.includes(parsed.sort as BrowseSort)
        ? (parsed.sort as BrowseSort)
        : defaultPreferences.sort,
      pinFavorites: typeof parsed.pinFavorites === 'boolean'
        ? parsed.pinFavorites
        : defaultPreferences.pinFavorites,
    };
  } catch {
    return defaultPreferences;
  }
}

export function useBrowsePreferences(storageKey: string, kind: ServerKind) {
  const [prefs, setPrefs] = useState<BrowsePreferences>(() => readBrowsePreferences(storageKey, kind));
  useEffect(() => {
    setPrefs(readBrowsePreferences(storageKey, kind));
  }, [storageKey, kind]);
  const update = useCallback((patch: Partial<BrowsePreferences>) => {
    setPrefs(current => {
      const next = { ...current, ...patch };
      try {
        localStorage.setItem(storageKey, JSON.stringify(next));
      } catch { /* ignore storage errors */ }
      return next;
    });
  }, [storageKey]);
  return [prefs, update] as const;
}

const labels: Record<BrowseSort, string> = {
  name: 'Alphabetical (A–Z)', name_desc: 'Reverse alphabetical (Z–A)', updated: 'Last update (newest first)',
  channel_number: 'Channel number (ascending)', channel_number_desc: 'Channel number (descending)',
};
const short: Record<BrowseSort, string> = {
  name: 'A–Z', name_desc: 'Z–A', updated: 'Last update', channel_number: 'Ch.', channel_number_desc: 'Ch.',
};

export function BrowseOrderControls({ kind, sort, pinFavorites, favoritesOnly, hidePin = false, changeSort, changePin }: {
  kind: ServerKind; sort: BrowseSort; pinFavorites: boolean; favoritesOnly: boolean; hidePin?: boolean;
  changeSort: (value: BrowseSort) => void; changePin: (value: boolean) => void;
}) {
  const [open, setOpen] = useState(false);
  const close = () => setOpen(false);
  useBackLayer(open, close);
  const options = allowedBrowseSorts(kind);
  return <>
    <Button onClick={() => setOpen(true)} aria-label={'Sort: ' + labels[sort]}>Sort: {short[sort]}{sort === 'channel_number' && <> <MaterialIcon name="arrow_upward" /></>}{sort === 'channel_number_desc' && <> <MaterialIcon name="arrow_downward" /></>} <ChevronDown size={16} /></Button>
    {!hidePin && <label className="browse-pin"><input type="checkbox" checked={pinFavorites} disabled={favoritesOnly}
      onChange={event => changePin(event.target.checked)} />Pin favorites</label>}
    {open && <Dialog title="Sort titles" close={close}>
      <div className="sort-options">{options.map(value =>
        <Button key={value} primary={sort === value} aria-pressed={sort === value}
          onClick={() => { changeSort(value); close(); }}>{labels[value]}</Button>)}</div>
    </Dialog>}
  </>;
}
