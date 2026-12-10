import { createContext, useCallback, useContext, useState, useEffect, useLayoutEffect, useRef, type ButtonHTMLAttributes, type CSSProperties, type MouseEvent, type ReactNode, type Ref, type RefObject } from 'react';
import { ChevronLeft, ChevronRight, Clapperboard, Film, Heart, Play, Search, Tv, X } from 'lucide-react';
import { clock, type Media } from './catalog';

export function Button({ primary, ...props }: ButtonHTMLAttributes<HTMLButtonElement> & { primary?: boolean; ref?: Ref<HTMLButtonElement> }) {
  return <button type="button" onMouseDown={props.tabIndex === -1 ? event => event.preventDefault() : undefined} {...props} className={`button ${primary ? 'selected' : ''} ${props.className ?? ''}`} />;
}

export function IconButton({ label, children, ...props }: ButtonHTMLAttributes<HTMLButtonElement> & { label: string; ref?: Ref<HTMLButtonElement> }) {
  return <Button {...props} className={`icon-button ${props.className ?? ''}`} aria-label={label} title={label} data-action-label={label}>{children}</Button>;
}

export function Filter({ label, value, change }: { label: string; value: string; change: (value: string) => void }) {
  return <label className="filter"><Search size={16} /><input aria-label={label.replace(/…|\.\.\./g, '')} type="search" placeholder={label} value={value} onChange={event => change(event.target.value)} /></label>;
}

export function Heading({ title, children, back, subtitle, browseToolbar }: { title: string; children?: ReactNode; back?: () => void; subtitle?: string; browseToolbar?: boolean | 'results' | 'heading' }) {
  return <header className={`heading ${back ? 'with-back' : ''}`} data-browse-toolbar={browseToolbar === 'heading' ? '' : undefined}><div>
    <h1>{back && <IconButton label="Back" onClick={back}><ChevronLeft /></IconButton>}{title}</h1>
    {subtitle && <p className="muted">{subtitle}</p>}
  </div>{children && <div className="tools" data-browse-toolbar={browseToolbar === true ? '' : browseToolbar === 'results' ? 'results' : undefined}>{children}</div>}</header>;
}

export function Tabs({ options, value, change }: { options: readonly (string | [string, string])[]; value: string; change: (value: string) => void }) {
  return <div className="tabs">{options.map(option => {
    const [key, label] = typeof option === 'string' ? [option, option] : option;
    return <Button key={key} primary={value === key} aria-pressed={value === key} onClick={() => change(key)}>{label}</Button>;
  })}</div>;
}

export function Meter({ value }: { value: number }) {
  return <div className="meter" aria-hidden="true"><span style={{ width: `${Math.max(0, Math.min(value, 1)) * 100}%` }} /></div>;
}

export function Artwork({ item, progress, badge, watched }: { item: Media; progress?: number; badge?: boolean; watched?: boolean }) {
  return <div className="artwork" style={{ '--art': item.color } as CSSProperties}>
    <Thumbnail src={item.artwork} />
    {badge && item.kind === 'YouTube' && <><span className="brand-badge"><Play size={12} fill="currentColor" /> YouTube</span>{item.seconds !== undefined && <span className="duration">{clock(item.seconds)}</span>}</>}
    {watched && <span className="watched-badge">Watched</span>}
    {progress !== undefined && <Meter value={progress} />}
  </div>;
}

export const ArtworkLoader = createContext<((path: string, signal: AbortSignal) => Promise<Blob>) | undefined>(undefined);

export function Thumbnail({ src, fallback }: { src?: string; fallback?: string }) {
  return <ThumbnailSource key={JSON.stringify([src, fallback])} src={src} fallback={fallback} />;
}

function ThumbnailSource({ src, fallback }: { src?: string; fallback?: string }) {
  const [failed, setFailed] = useState(false);
  const actual = failed ? fallback : src ?? fallback;
  const fail = useCallback(() => setFailed(true), []);
  const onError = !failed && src && fallback ? fail : undefined;
  const load = useContext(ArtworkLoader);
  return actual && load && actual.startsWith('/api/v1/artwork?')
    ? <ServerThumbnail key={actual} src={actual} load={load} onError={onError} />
    : <ThumbnailImage src={actual} onError={onError} />;
}

function ThumbnailImage({ src, onError }: { src?: string; onError?: () => void }) {
  return src ? <img key={src} className="thumbnail" src={src} alt="" loading="lazy" decoding="async"
    onLoad={event => event.currentTarget.classList.add('is-loaded')}
    onError={event => { event.currentTarget.hidden = true; onError?.(); }} /> : null;
}

function ServerThumbnail({ src, load, onError }: {
  src: string; load: (path: string, signal: AbortSignal) => Promise<Blob>; onError?: () => void;
}) {
  const marker = useRef<HTMLSpanElement>(null);
  const [url, setUrl] = useState<string>();
  useEffect(() => {
    const request = new AbortController();
    let objectUrl: string | undefined;
    const observer = new IntersectionObserver(entries => {
      if (!entries.some(entry => entry.isIntersecting)) return;
      observer.disconnect();
      void load(src, request.signal).then(blob => {
        if (request.signal.aborted) return;
        objectUrl = URL.createObjectURL(blob);
        setUrl(objectUrl);
      }).catch(() => { if (!request.signal.aborted) onError?.(); });
    }, { rootMargin: '150px' });
    if (marker.current) observer.observe(marker.current);
    return () => {
      observer.disconnect();
      request.abort();
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  }, [src, load, onError]);
  return url ? <ThumbnailImage src={url} onError={onError} /> : <span ref={marker} aria-hidden="true" className="thumbnail-observer" />;
}

export function Favorite({ title, active, portal, action }: { title: string; active: boolean; portal?: boolean; action: () => void }) {
  const highlighted = active || portal;
  const label = `${active ? 'Remove' : 'Add'} ${title} ${active ? 'from' : 'to'} ${portal ? 'profile favorites (portal favorite)' : 'favorites'}`;
  return <IconButton tabIndex={-1} className={`favorite ${highlighted ? 'is-favorite' : ''}`} label={label} aria-pressed={active} onClick={action}><Heart fill={highlighted ? 'currentColor' : 'none'} /></IconButton>;
}

export function Card({ item, open, favorite, active, portalFavorite, progress, caption, watched, onHold, passiveFavorite }: {
  item: Media; open: () => void; favorite?: () => void; active?: boolean; portalFavorite?: boolean;
  progress?: number; caption?: string | null; watched?: boolean; onHold?: () => void; passiveFavorite?: boolean;
}) {
  const holdTimer = useRef<number | undefined>(undefined);
  const held = useRef(false);
  const cancelHold = () => {
    window.clearTimeout(holdTimer.current);
    holdTimer.current = undefined;
  };
  useEffect(() => () => window.clearTimeout(holdTimer.current), []);
  const startHold = () => {
    if (!onHold) return;
    cancelHold();
    held.current = false;
    holdTimer.current = window.setTimeout(() => {
      holdTimer.current = undefined;
      held.current = true;
      onHold();
    }, 550);
  };
  return <article className={`card ${item.kind === 'YouTube' ? 'landscape' : ''} ${item.kind === 'Live TV' ? 'channel-card' : ''}`}>
    <button className="card-link" data-focus-id={item.id} onClick={() => {
      if (!held.current) open();
      held.current = false;
    }}
      onKeyDown={onHold && (event => {
        if (event.key !== 'Enter') return;
        event.preventDefault();
        if (!event.repeat) startHold();
      })}
      onKeyUp={onHold && (event => {
        if (event.key !== 'Enter' || holdTimer.current === undefined) return;
        event.preventDefault();
        cancelHold();
        open();
      })}
      onPointerDown={onHold && (event => { if (event.button === 0) startHold(); })}
      onPointerUp={onHold && cancelHold} onPointerLeave={onHold && cancelHold}
      onPointerCancel={onHold && cancelHold} onBlur={onHold && cancelHold}
      onContextMenu={onHold && (event => {
        event.preventDefault();
        if (event.button === 2 || (event.button === 0 && event.detail === 0)) onHold();
      })}>
      {item.kind === 'Live TV' ? <div className="channel-art" aria-hidden="true"><Thumbnail src={item.artwork} fallback={item.fallbackArtwork} /><span>{item.meta}</span></div> : <Artwork item={item} progress={progress} watched={watched} badge />}
      <strong>{item.title}</strong>
      {item.kind !== 'Live TV' && caption !== null && <small>{caption ?? item.meta}</small>}
    </button>
    {passiveFavorite ? <span className={`favorite favorite-indicator ${active || portalFavorite ? 'is-favorite' : ''}`} aria-hidden="true"><Heart fill={active || portalFavorite ? 'currentColor' : 'none'} /></span> : favorite && <Favorite title={item.title} active={!!active} portal={portalFavorite} action={favorite} />}
  </article>;
}

export function Shelf({ title, children }: { title: string; children: ReactNode }) {
  const rail = useRef<HTMLDivElement>(null);
  function scroll(direction: number) {
    rail.current?.scrollBy({ left: direction * rail.current.clientWidth * .7, behavior: 'smooth' });
  }
  return <section className="shelf" aria-label={title}><div className="shelf-heading"><h2>{title}</h2><div>
    <IconButton tabIndex={-1} label={`Previous ${title}`} onClick={() => scroll(-1)}><ChevronLeft /></IconButton>
    <IconButton tabIndex={-1} label={`More ${title}`} onClick={() => scroll(1)}><ChevronRight /></IconButton>
  </div></div><div className="rail" ref={rail}>{children}</div></section>;
}

/** Reserve a consistent artwork slot, even while loading or on image failure. */
export function RowArtwork({ src, fallback, kind }: { src?: string; fallback?: string; kind?: string }) {
  const Glyph = kind === 'live' ? Tv : kind === 'series' || kind === 'episode' ? Clapperboard : kind === 'video' || kind === 'channel' ? Play : Film;
  return <span className="row-artwork" aria-hidden="true">
    <Glyph className="row-artwork-placeholder" size={20} />
    <Thumbnail src={src} fallback={fallback} />
  </span>;
}

export function Row({ title, detail, open, trailing, leading, onFocus, onHold }: { title: string; detail?: string; open?: (event: MouseEvent<HTMLButtonElement>) => void; trailing?: ReactNode; leading?: ReactNode; onFocus?: () => void; onHold?: () => void }) {
  const timer = useRef<number | undefined>(undefined);
  const held = useRef(false);
  const clear = () => { window.clearTimeout(timer.current); timer.current = undefined; };
  const holdHandlers = onHold ? {
    onPointerDown: () => { held.current = false; clear(); timer.current = window.setTimeout(() => { held.current = true; onHold(); }, 550); },
    onPointerUp: clear,
    onPointerLeave: clear,
    onContextMenu: (event: React.MouseEvent) => { event.preventDefault(); held.current = true; clear(); onHold(); },
  } : {};
  const activate = (event: MouseEvent<HTMLButtonElement>) => {
    if (held.current) { event.preventDefault(); held.current = false; return; }
    open?.(event);
  };
  const content = <>{leading && <span className="row-leading">{leading}</span>}<span><strong>{title}</strong>{detail && <small>{detail}</small>}</span></>;
  return <div className="row">{open ? <button className="row-main" {...holdHandlers} onClick={activate} onFocus={onFocus}>{content}</button> : <div className="row-main">{content}</div>}{trailing}</div>;
}

export function Dialog({ title, children, close, className = '', initialFocus }: {
  title: string; children: ReactNode; close: () => void; className?: string; initialFocus?: RefObject<HTMLElement | null>;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const element = dialog.current!;
    const opener = document.activeElement;
    element.showModal();
    initialFocus?.current?.focus({ preventScroll: true });
    return () => {
      element.close();
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus({ preventScroll: true });
    };
  }, [initialFocus]);
  return <dialog ref={dialog} className={className} aria-label={title} onCancel={event => { event.preventDefault(); close(); }} onClick={event => { if (event.target === dialog.current) close(); }}>
    <div className="dialog-inner"><header><h2>{title}</h2><IconButton label="Close" onClick={close}><X /></IconButton></header>{children}</div>
  </dialog>;
}

export type DialogAction = { label: string; run: () => void; disabled?: boolean; primary?: boolean };

/** Common media action menu. Each action occupies its own row for consistent
 * remote/keyboard traversal, regardless of title length or action count. */
export function ActionDialog({ title, subtitle, actions, close, error, busy, note }: {
  title: string; subtitle: string; actions: DialogAction[]; close: () => void;
  error?: string; busy?: boolean; note?: string;
}) {
  const initialFocus = useRef<HTMLButtonElement>(null);
  const preferred = actions.findIndex(action => action.primary && !action.disabled);
  const first = preferred >= 0 ? preferred : actions.findIndex(action => !action.disabled);
  return <Dialog className="media-action-dialog" title={title} close={() => { if (!busy) close(); }} initialFocus={initialFocus}>
    <p className="media-action-subtitle">{subtitle}</p>
    {note && <p className="media-action-note">{note}</p>}
    {error && <p className="media-action-error" role="alert">{error}</p>}
    <footer>{actions.map((action, i) => <Button key={i} ref={i === first ? initialFocus : undefined}
      primary={action.primary} disabled={busy || action.disabled} onClick={action.run}>{action.label}</Button>)}</footer>
  </Dialog>;
}

export const browsePageSize = 40;

export function BrowseLoadMarker({ shown, total, loadMore }: { shown: number; total?: number; loadMore: () => void }) {
  const marker = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const element = marker.current;
    if (!element) return;
    const observer = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting) return;
      observer.disconnect();
      loadMore();
    }, { rootMargin: '120px' });
    observer.observe(element);
    return () => observer.disconnect();
  }, [shown, total, loadMore]);
  return total === undefined || shown < total ? <div ref={marker} className="browse-load-marker" aria-hidden="true" /> : null;
}

export function Empty({ children = 'No matches found' }: { children?: ReactNode }) {
  return <p className="empty muted">{children}</p>;
}
