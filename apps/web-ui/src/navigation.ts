import { createContext, useContext, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type SetStateAction } from 'react';
import { isTv, showTvKeyboard } from './platform';

const selector = 'button:not(:disabled),a[href],summary,input:not(:disabled),select:not(:disabled),textarea:not(:disabled),[tabindex="0"]';
const directions: Record<string, [number, number]> = {
  ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1],
};
const textInputTypes = ['search', 'text', 'password', 'url', 'email', 'number', 'tel'];
const zone = '[data-focus-zone],.rail,.categories,.channel-list,.season-list,.episode-list,.settings-nav,.settings-main,.profile-popover,nav';
const topControls = 'header,.shelf-heading,.tabs,.detail-hero .actions,.feed-title,.feed-controls,.filter';
const scrollable = 'main,.rail,.sidebar nav,.channel-list,.phone-queue,.browse-layout > .categories,.browse-layout > section,.live-layout > .categories,.live-preview';
const surface = () => document.querySelector('dialog[open],.tv-fullscreen') ?? document;
const focusables = (root: ParentNode) => [...root.querySelectorAll<HTMLElement>(selector)].filter(element =>
  element.tabIndex >= 0 && !element.closest('[inert],details:not([open]) > :not(summary)') &&
  element.getClientRects().length && getComputedStyle(element).visibility === 'visible');
const identity = (element: HTMLElement) =>
  element.dataset.focusId || (element.getAttribute('aria-label') || element.getAttribute('href') || element.textContent?.trim());

function focus(element: HTMLElement, behavior: ScrollBehavior = 'instant') {
  element.focus({ preventScroll: true });
  if (isTv) element.scrollIntoView({ inline: 'nearest', block: 'nearest', behavior });
  else element.scrollIntoView({ inline: 'nearest', block: 'nearest' });
}

function moveBetweenHomeShelves(active: HTMLElement, shelf: Element, direction: number, candidates: HTMLElement[]) {
  const shelves = [...(shelf.parentElement?.querySelectorAll(':scope > .shelf') ?? [])];
  const origin = active.getBoundingClientRect();
  const center = origin.left + origin.width / 2;
  for (let index = shelves.indexOf(shelf) + direction; index >= 0 && index < shelves.length; index += direction) {
    const rail = shelves[index].querySelector('.rail');
    if (!rail) continue;
    const viewport = rail.getBoundingClientRect();
    let nearest: HTMLElement | undefined;
    let distance = Infinity;
    for (const candidate of candidates) {
      if (!rail.contains(candidate)) continue;
      const rect = candidate.getBoundingClientRect();
      // Avoid jumping to off-screen cards in horizontally scrolled shelves.
      if (rect.right <= viewport.left || rect.left >= viewport.right) continue;
      const delta = Math.abs(rect.left + rect.width / 2 - center);
      if (delta < distance) {
        nearest = candidate;
        distance = delta;
      }
    }
    if (nearest) {
      focus(nearest);
      return;
    }
  }
}

export function useDirectionalFocus() {
  useEffect(() => {
    function navigate(event: KeyboardEvent) {
      if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) return;
      if (event.repeat && event.key === 'Enter') { event.preventDefault(); return; }
      const active = document.activeElement;
      const textInput = active instanceof HTMLInputElement && textInputTypes.includes(active.type);
      if (isTv && event.key === 'Enter' && active instanceof HTMLInputElement && active.type === 'checkbox' && !active.disabled) {
        event.preventDefault();
        active.click();
        return;
      }
      if (isTv && event.key === 'Enter' && (textInput || active instanceof HTMLTextAreaElement) &&
          !active.readOnly && !active.disabled) {
        event.preventDefault();
        showTvKeyboard();
        return;
      }
      const axis = directions[event.key];
      if (!axis) return;
      if (active instanceof HTMLInputElement && axis[0]) {
        if (active.type === 'range') return;
        if (textInput && active.value && (active.selectionStart === null ||
            active.selectionStart !== active.selectionEnd ||
            (axis[0] < 0 ? active.selectionStart > 0 : active.selectionStart < active.value.length))) return;
      }
      if ((!isTv && active instanceof HTMLSelectElement) || active instanceof HTMLTextAreaElement) return;
      const candidates = focusables(surface());
      if (!(active instanceof HTMLElement) || !candidates.includes(active)) {
        if (candidates[0]) focus(candidates[0]);
        event.preventDefault();
        return;
      }
      const [dx, dy] = axis;
      // Settings is a two-pane view. Do not require vertical overlap with the
      // selected tab: the panel's first control may sit much higher or lower.
      const settingsNav = active.closest('.settings-nav');
      const settingsMain = active.closest('.settings-main');
      if (dx > 0 && settingsNav) {
        const first = candidates.find(element => element.closest('.settings-main'));
        if (first) focus(first);
        event.preventDefault();
        return;
      }
      if (dx < 0 && settingsMain) {
        const panelControls = candidates.filter(element => settingsMain.contains(element));
        if (active === panelControls[0]) {
          const tab = candidates.find(element => element.matches('.settings-nav [aria-pressed="true"]'));
          if (tab) focus(tab);
          event.preventDefault();
          return;
        }
      }
      // A newly opened profile menu starts at the active profile. Keep vertical
      // traversal inside it instead of jumping back into the underlying shell.
      const profileMenu = active.closest('.profile-popover');
      if (profileMenu && dy) {
        const items = candidates.filter(element => profileMenu.contains(element));
        const next = items[items.indexOf(active) + dy];
        if (next) focus(next);
        event.preventDefault();
        return;
      }
      // The close button is usually at the far right of a dialog; geometry
      // alone can skip its body and jump directly to the footer.
      const dialog = active.closest('dialog[open]');
      if (dialog && dy) {
        const controls = candidates.filter(element => dialog.contains(element));
        const close = controls.find(element => element.closest('header'));
        const body = controls.find(element => !element.closest('header,footer'));
        if (dy > 0 && active === close) {
          const next = body ?? controls.find(element => element.closest('footer'));
          if (next) focus(next);
          event.preventDefault();
          return;
        }
        if (dy < 0 && active === body && close) {
          focus(close);
          event.preventDefault();
          return;
        }
      }
      // Details actions can wrap at TV widths. Traverse their declared order
      // horizontally so added actions stay reachable without jumping to seasons.
      const detailActions = active.closest('.detail-hero .actions');
      if (dx && detailActions) {
        const actions = candidates.filter(element => detailActions.contains(element));
        const next = actions[actions.indexOf(active) + dx];
        if (next) focus(next);
        event.preventDefault();
        return;
      }
      const seasonList = active.closest('.season-list');
      const episodeLayout = active.closest('.episode-layout');
      if (dx > 0 && seasonList && episodeLayout) {
        const first = candidates.find(element => episodeLayout.contains(element) && element.matches('.episode-list .row-main'));
        if (first) focus(first);
        event.preventDefault();
        return;
      }
      const episodeRow = active.closest('.episode-list .row');
      if (dx && episodeRow && episodeLayout) {
        const rowControls = candidates.filter(element => episodeRow.contains(element));
        const next = rowControls[rowControls.indexOf(active) + dx];
        if (next) focus(next);
        else if (dx < 0) {
          const season = candidates.find(element => episodeLayout.contains(element) && element.matches('.season-list [aria-pressed="true"]'));
          if (season) focus(season);
        }
        event.preventDefault();
        return;
      }
      const homeShelf = isTv ? active.closest('.home > .shelf') : null;
      if (homeShelf && dy) {
        event.preventDefault();
        moveBetweenHomeShelves(active, homeShelf, dy, candidates);
        return;
      }
      const rail = isTv && dx ? active.closest('.rail') : null;
      if (rail) {
        const siblings = candidates.filter(candidate => rail.contains(candidate));
        const adjacent = siblings[siblings.indexOf(active) + dx];
        if (adjacent) {
          focus(adjacent, event.repeat ? 'instant' : 'smooth');
          event.preventDefault();
          return;
        }
        if (dx > 0) { event.preventDefault(); return; }
        const homeLink = homeShelf && candidates.find(candidate => candidate.matches('nav [aria-current="page"]'));
        if (homeLink) {
          event.preventDefault();
          focus(homeLink);
          return;
        }
      }
      const source = active.getBoundingClientRect();
      const currentZone = active.closest(zone);
      const sourceControls = active.closest(topControls);
      let winner: HTMLElement | undefined;
      let score = Infinity;
      for (const candidate of candidates) {
        if (candidate === active) continue;
        if (dx && !!candidate.closest(topControls) !== !!sourceControls) continue;
        const targetZone = candidate.closest(zone);
        const target = candidate.getBoundingClientRect();
        // Move along a row. Between content columns, allow the closest row
        // even when one list (e.g. seasons) is shorter than its neighbor.
        if (dx && (target.bottom <= source.top || target.top >= source.bottom) &&
            targetZone === currentZone) continue;
        const tx = target.x + target.width / 2 - source.x - source.width / 2;
        const ty = target.y + target.height / 2 - source.y - source.height / 2;
        const ahead = tx * dx + ty * dy;
        if (ahead <= 4) continue;
        const cross = Math.abs(tx * dy + ty * dx);
        const gap = dx
          ? Math.max(0, target.top - source.bottom, source.top - target.bottom)
          : Math.max(0, target.left - source.right, source.left - target.right);
        if (isTv && targetZone !== currentZone) {
          // Only enter the visible portion of a neighboring horizontal shelf.
          const rail = candidate.closest('.rail');
          const railRect = rail?.getBoundingClientRect();
          if (railRect && (target.left >= railRect.right || target.right <= railRect.left)) continue;
          if (dx && currentZone?.classList.contains('rail') && targetZone?.classList.contains('rail')) continue;
        }
        const candidateScore = ahead + cross * .65 + gap * 2.5;
        if (candidateScore < score) {
          score = candidateScore;
          winner = candidate;
        }
      }
      if (winner) focus(winner, event.repeat ? 'instant' : 'smooth');
      if (winner || dx || isTv) event.preventDefault();
    }
    window.addEventListener('keydown', navigate);
    return () => window.removeEventListener('keydown', navigate);
  }, []);
}

export function usePlaybackFocus() {
  const lastControl = useRef<HTMLButtonElement>(null);
  return (event: ReactKeyboardEvent<HTMLElement>) => {
    if (!isTv || event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) return;
    const { currentTarget: player, key, target } = event;
    const seek = player.querySelector<HTMLInputElement>('.seek:not(:disabled)');
    const controls = [...player.querySelectorAll<HTMLButtonElement>('.playback-controls > button:not(:disabled)')];
    const index = controls.findIndex(button => button === target);
    if (index >= 0 && (key === 'ArrowLeft' || key === 'ArrowRight')) {
      event.preventDefault();
      controls[index + (key === 'ArrowLeft' ? -1 : 1)]?.focus();
    } else if (index >= 0 && key === 'ArrowUp' && seek) {
      event.preventDefault();
      lastControl.current = controls[index];
      seek.focus();
    } else if (seek && target === seek && key === 'ArrowDown' && controls.length) {
      event.preventDefault();
      const previous = lastControl.current;
      (previous && controls.includes(previous) ? previous : controls[0]).focus();
    }
  };
}

interface FocusSnapshot {
  id: ReturnType<typeof identity>;
  zone: string | null | undefined;
  index: number;
  scroll: [number, number][];
}

export function captureFocus(): FocusSnapshot {
  const candidates = focusables(document);
  const element = document.activeElement;
  const index = element instanceof HTMLElement ? candidates.indexOf(element) : -1;
  return {
    id: index >= 0 ? identity(candidates[index]) : undefined,
    zone: index >= 0 ? candidates[index].closest('[aria-label]:not(button):not(input)')?.getAttribute('aria-label') : undefined,
    index,
    scroll: [...document.querySelectorAll(scrollable)].map(node => [node.scrollLeft, node.scrollTop]),
  };
}

export function restoreFocus(snapshot?: FocusSnapshot) {
  const candidates = focusables(document);
  const exact = snapshot?.id ? candidates.find(element => identity(element) === snapshot.id &&
      element.closest('[aria-label]:not(button):not(input)')?.getAttribute('aria-label') === snapshot.zone) : undefined;
  const target = exact ?? (snapshot?.id ? candidates.at(snapshot.index) : undefined);
  const fallback = candidates.find(element => element.matches('.detail-hero .actions .selected, .playback-controls > button:first-child'))
    ?? candidates.find(element => element.matches('nav [aria-current="page"]')) ?? candidates[0];
  if (target || isTv) (target ?? fallback)?.focus({ preventScroll: true });
  document.querySelectorAll(scrollable).forEach((node, index) => {
    const [left, top] = snapshot?.scroll[index] ?? [0, 0];
    node.scrollTo({ left, top, behavior: 'instant' });
  });
  return !!exact;
}

export function focusSection() {
  const main = document.querySelector('main');
  if (!main) return;
  const candidates = focusables(main);
  const first = candidates.find(element => element.matches('.card-link, .row-main, .categories .selected'))
    ?? candidates[0];
  if (first) focus(first);
}

export const ViewEntry = createContext(0);
const viewState = new Map<string, unknown>();

export function discardViewsAfter(id: number) {
  for (const key of viewState.keys()) if (Number(key.split(':', 1)[0]) > id) viewState.delete(key);
}
export function useViewState<T>(name: string, initial: T): [T, (value: SetStateAction<T>) => void] {
  const key = `${useContext(ViewEntry)}:${name}`;
  const [value, setValue] = useState<T>(() => viewState.has(key) ? viewState.get(key) as T : initial);
  return [value, next => {
    const updated = typeof next === 'function' ? (next as (value: T) => T)(value) : next;
    viewState.set(key, updated);
    setValue(updated);
  }];
}

// Fullscreen controls and popovers claim Back before the route changes.
export function useBackLayer(active: boolean, dismiss: () => void) {
  const callback = useRef(dismiss);
  callback.current = dismiss;
  useLayoutEffect(() => {
    if (!active) return;
    const close = (event: Event) => {
      if (event.defaultPrevented) return;
      event.preventDefault();
      callback.current();
    };
    window.addEventListener('stalker-dismiss', close);
    return () => window.removeEventListener('stalker-dismiss', close);
  }, [active]);
}
