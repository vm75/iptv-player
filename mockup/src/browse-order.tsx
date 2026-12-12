import { useState } from 'react';
import { ChevronDown } from 'lucide-react';
import { Button, Dialog, MaterialIcon } from './ui';

export type BrowseSort = 'name' | 'name_desc' | 'updated' | 'channel_number' | 'channel_number_desc';

const labels: Record<BrowseSort, string> = {
  name: 'Alphabetical (A–Z)', name_desc: 'Reverse alphabetical (Z–A)', updated: 'Last update (newest first)',
  channel_number: 'Channel number (ascending)', channel_number_desc: 'Channel number (descending)',
};
const short: Record<BrowseSort, string> = {
  name: 'A–Z', name_desc: 'Z–A', updated: 'Last update', channel_number: 'Ch.', channel_number_desc: 'Ch.',
};

export function BrowseOrderControls({ kind, sort, pinFavorites, favoritesOnly, hidePin = false, changeSort, changePin }: {
  kind: 'live' | 'movie' | 'series'; sort: BrowseSort; pinFavorites: boolean; favoritesOnly: boolean; hidePin?: boolean;
  changeSort: (value: BrowseSort) => void; changePin: (value: boolean) => void;
}) {
  const [open, setOpen] = useState(false);
  const close = () => setOpen(false);
  const options: BrowseSort[] = kind === 'live'
    ? ['name', 'name_desc', 'channel_number', 'channel_number_desc']
    : ['name', 'name_desc', 'updated'];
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
