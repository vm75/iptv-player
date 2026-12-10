import { useEffect, useLayoutEffect, useRef, type Ref, type ButtonHTMLAttributes, type CSSProperties, type ReactNode } from 'react';
import { ChevronLeft, ChevronRight, Heart, Play, Search, X } from 'lucide-react';
import { clock, type Media } from './catalog';

export function Button({ primary, ...props }: ButtonHTMLAttributes<HTMLButtonElement> & { primary?: boolean; ref?: Ref<HTMLButtonElement> }) {
  return <button type="button" {...props} className={`button ${primary ? 'selected' : ''} ${props.className ?? ''}`} />;
}

export function HoldButton({ children, onHold, onClick, ...props }: ButtonHTMLAttributes<HTMLButtonElement> & {
  onHold: () => void; ref?: Ref<HTMLButtonElement>;
}) {
  const timer = useRef<number | undefined>(undefined);
  const held = useRef(false);
  const begin = () => {
    window.clearTimeout(timer.current);
    held.current = false;
    timer.current = window.setTimeout(() => { timer.current = undefined; held.current = true; onHold(); }, 550);
  };
  const end = () => { window.clearTimeout(timer.current); timer.current = undefined; };
  useEffect(() => () => window.clearTimeout(timer.current), []);
  return <Button {...props} onClick={event => {
    if (held.current) { held.current = false; event.preventDefault(); return; }
    onClick?.(event);
  }} onPointerDown={event => { props.onPointerDown?.(event); if (event.button === 0) begin(); }}
    onPointerUp={event => { props.onPointerUp?.(event); end(); }} onPointerCancel={event => { props.onPointerCancel?.(event); end(); }}
    onPointerLeave={event => { props.onPointerLeave?.(event); end(); }} onContextMenu={event => {
      event.preventDefault(); props.onContextMenu?.(event); held.current = true; onHold();
    }} onKeyDown={event => { props.onKeyDown?.(event); if (event.key === 'Enter' && !event.repeat) begin(); }}
    onKeyUp={event => { props.onKeyUp?.(event); if (event.key === 'Enter') end(); }}>{children}</Button>;
}

export function IconButton({ label, children, ...props }: ButtonHTMLAttributes<HTMLButtonElement> & { label: string; ref?: Ref<HTMLButtonElement> }) {
  return <Button {...props} className={`icon-button ${props.className ?? ''}`} aria-label={label} title={label}>{children}</Button>;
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

export function Tabs({ options, value, change }: { options: (string | [string, string])[]; value: string; change: (value: string) => void }) {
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
    {badge && item.kind === 'YouTube' && <><span className="brand-badge"><Play size={12} fill="currentColor" /> YouTube</span><span className="duration">{clock(item.seconds ?? 0)}</span></>}
    {watched && <span className="watched-badge">Watched</span>}
    {progress !== undefined && <Meter value={progress} />}
  </div>;
}

export function Favorite({ title, active, action }: { title: string; active: boolean; action: () => void }) {
  return <IconButton tabIndex={-1} onMouseDown={event => event.preventDefault()} className={`favorite ${active ? 'is-favorite' : ''}`} label={`${active ? 'Remove' : 'Add'} ${title} ${active ? 'from' : 'to'} favorites`} aria-pressed={active} onClick={action}><Heart fill={active ? 'currentColor' : 'none'} /></IconButton>;
}

export function Card({ item, open, favorite, active, progress, caption, watched, onHold, passiveFavorite }: {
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
      {item.kind === 'Live TV' ? <div className="channel-art">{item.meta}</div> : <Artwork item={item} progress={progress} watched={watched} badge />}
      <strong>{item.title}</strong>
      {item.kind !== 'Live TV' && caption !== null && <small>{caption ?? item.meta}</small>}
    </button>
    {passiveFavorite ? <span className={`favorite favorite-indicator ${active ? 'is-favorite' : ''}`} aria-hidden="true"><Heart fill={active ? 'currentColor' : 'none'} /></span> : favorite && <Favorite title={item.title} active={!!active} action={favorite} />}
  </article>;
}

export function Shelf({ title, children }: { title: string; children: ReactNode }) {
  const rail = useRef<HTMLDivElement>(null);
  function scroll(direction: number) {
    rail.current?.scrollBy({ left: direction * rail.current.clientWidth * .7, behavior: 'smooth' });
  }
  return <section className="shelf" aria-label={title}><div className="shelf-heading"><h2>{title}</h2><div>
    <IconButton tabIndex={-1} onMouseDown={event => event.preventDefault()} label={`Previous ${title}`} onClick={() => scroll(-1)}><ChevronLeft /></IconButton>
    <IconButton tabIndex={-1} onMouseDown={event => event.preventDefault()} label={`More ${title}`} onClick={() => scroll(1)}><ChevronRight /></IconButton>
  </div></div><div className="rail" ref={rail}>{children}</div></section>;
}

export function Row({ title, detail, open, onHold, trailing, leading }: { title: string; detail?: string; open?: () => void; onHold?: () => void; trailing?: ReactNode; leading?: ReactNode }) {
  const content = <>{leading && <span className="row-leading">{leading}</span>}<span><strong>{title}</strong>{detail && <small>{detail}</small>}</span></>;
  return <div className="row">{open ? onHold ? <HoldButton className="row-main" onHold={onHold} onClick={open}>{content}</HoldButton> : <button className="row-main" onClick={open}>{content}</button> : <div className="row-main">{content}</div>}{trailing}</div>;
}

export function Dialog({ title, children, close, className = '' }: { title: string; children: ReactNode; close: () => void; className?: string }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const element = dialog.current!;
    const opener = document.activeElement;
    element.showModal();
    return () => {
      element.close();
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus({ preventScroll: true });
    };
  }, []);
  return <dialog ref={dialog} className={className} aria-label={title} onCancel={event => { event.preventDefault(); close(); }} onClick={event => { if (event.target === dialog.current) close(); }}>
    <div className="dialog-inner"><header><h2>{title}</h2><IconButton label="Close" onClick={close}><X /></IconButton></header>{children}</div>
  </dialog>;
}

export type DialogAction = { label: string; run: () => void; disabled?: boolean; primary?: boolean };

export function ActionDialog({ title, subtitle, actions, close }: {
  title: string; subtitle: string; actions: DialogAction[]; close: () => void;
}) {
  const initialFocus = useRef<HTMLButtonElement>(null);
  const preferred = actions.findIndex(action => action.primary && !action.disabled);
  const first = preferred >= 0 ? preferred : actions.findIndex(action => !action.disabled);
  return <Dialog className="media-action-dialog" title={title} close={close}>
    <p className="media-action-subtitle">{subtitle}</p>
    <footer>{actions.map((action, index) => <Button key={index} ref={index === first ? initialFocus : undefined}
      primary={action.primary} disabled={action.disabled} onClick={action.run}>{action.label}</Button>)}</footer>
  </Dialog>;
}

export const browsePageSize = 8;

export function BrowseLoadMarker({ shown, total, loadMore }: { shown: number; total: number; loadMore: () => void }) {
  const marker = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const element = marker.current;
    if (!element) return;
    const observer = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting) return;
      observer.disconnect();
      loadMore();
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, [shown, total, loadMore]);
  return shown < total ? <div ref={marker} className="browse-load-marker" aria-hidden="true" /> : null;
}

export function Empty({ children = 'No matches found' }: { children?: ReactNode }) {
  return <p className="empty muted">{children}</p>;
}
