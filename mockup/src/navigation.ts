import { useEffect } from 'react';

const selector = 'button:not(:disabled),a[href],summary,input:not(:disabled),select:not(:disabled),[tabindex="0"]';
const axes = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };

function controls(scope: ParentNode) {
  return [...scope.querySelectorAll<HTMLElement>(selector)].filter(element =>
    element.getAttribute('tabindex') !== '-1' && element.getClientRects().length && getComputedStyle(element).visibility === 'visible');
}

function directionalTarget(active: HTMLElement, candidates: HTMLElement[], [dx, dy]: number[], sameRow = false) {
  const source = active.getBoundingClientRect();
  const x = source.x + source.width / 2;
  const y = source.y + source.height / 2;
  let best: HTMLElement | undefined;
  let bestScore = Infinity;
  for (const candidate of candidates) {
    if (candidate === active) continue;
    const target = candidate.getBoundingClientRect();
    if (sameRow && (target.bottom <= source.top || target.top >= source.bottom)) continue;
    const tx = target.x + target.width / 2 - x;
    const ty = target.y + target.height / 2 - y;
    const ahead = tx * dx + ty * dy;
    if (ahead <= 4) continue;
    const cross = Math.abs(tx * dy + ty * dx);
    const gap = dx
      ? Math.max(0, target.top - source.bottom, source.top - target.bottom)
      : Math.max(0, target.left - source.right, source.left - target.right);
    const score = ahead + cross * .65 + gap * 2.5;
    if (score < bestScore) {
      best = candidate;
      bestScore = score;
    }
  }
  return best;
}

export function useDirectionalFocus() {
  useEffect(() => {
    const toolbarOrigins = new WeakMap<Element, HTMLElement>();
    const paneOrigins = new WeakMap<Element, HTMLElement>();

    function navigate(event: KeyboardEvent) {
      if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) return;
      const active = document.activeElement;
      const dialog = document.querySelector('dialog[open], .fixture-fullscreen');
      const axis = axes[event.key as keyof typeof axes];
      if (!(active instanceof HTMLElement)) return;

      const overlay = active.closest<HTMLElement>('.player-overlay');
      if (axis && overlay) {
        const [horizontal, vertical] = axis;
        const bar = active.closest('.overlay-header, .playback-controls, .player-options');
        if (horizontal) {
          if (active instanceof HTMLInputElement && active.type === 'range') return;
          if (active instanceof HTMLSelectElement && !bar?.matches('.player-options')) return;
          if (bar) {
            const items = controls(bar);
            event.preventDefault();
            items[items.indexOf(active) + horizontal]?.focus();
            return;
          }
        }
        if (vertical) {
          if (active instanceof HTMLSelectElement) return;
          const tiers = [
            controls(overlay.querySelector('.overlay-header') ?? overlay).filter(item => item.closest('.overlay-header')),
            controls(overlay).filter(item => item.matches('.seek')),
            controls(overlay).filter(item => item.closest('.player-options')),
            controls(overlay).filter(item => item.closest('.playback-controls')),
          ].filter(tier => tier.length > 0);
          const currentTier = tiers.findIndex(tier => tier.includes(active));
          if (currentTier >= 0) {
            const nextTier = tiers[currentTier + vertical];
            event.preventDefault();
            if (nextTier) nextTier[0]?.focus();
            return;
          }
        }
      }

      if (!dialog) {
        const main = document.querySelector('main');
        const pane = active.closest<HTMLElement>('[data-browse-pane]');
        const toolbar = active.closest('[data-browse-toolbar]');
        const top = main?.querySelector('[data-browse-toolbar]');
        const sidebar = document.querySelector('.sidebar nav');
        const sidebarEntry = sidebar?.querySelector<HTMLElement>('[aria-current="page"]');
        const category = main?.querySelector('[data-browse-pane="categories"], [data-browse-pane="subscriptions"]');
        const result = main?.querySelector('[data-browse-pane="channels"], [data-browse-pane="results"], [data-browse-pane="library"]');
        const libraryTabs = main?.querySelector('.library-tabs[data-browse-toolbar]');
        const preview = main?.querySelector('[data-browse-pane="preview"]');

        function move(target?: HTMLElement | null) {
          event.preventDefault();
          target?.focus();
        }

        function enterPane(destination?: Element | null) {
          if (!destination) return move();
          const items = controls(destination).filter(item => !item.closest('[data-browse-toolbar]') && !item.hasAttribute('data-list-config'));
          const selected = items.find(item => item.matches('[aria-pressed="true"], .channel-row.selected > button, .selected > .row > .row-main, .program.selected'));
          paneOrigins.set(destination, active as HTMLElement);
          const libraryControls = destination === result && libraryTabs ? controls(libraryTabs) : [];
          move(selected ?? items[0] ?? libraryControls.find(item => item.getAttribute('aria-pressed') === 'true') ?? libraryControls[0]);
        }

        function enterToolbar(destination = top) {
          if (!destination) return move();
          const items = controls(destination);
          toolbarOrigins.set(destination, active as HTMLElement);
          const target = destination.matches('.dates, .library-tabs')
            ? items.find(item => item.getAttribute('aria-pressed') === 'true') ?? items[0]
            : destination.matches('.heading')
              ? active?.closest('.guide') ? items[items.length - 1] : items[0]
              : items[0];
          move(target);
        }

        if (toolbar) {
          const items = controls(toolbar);
          const index = items.indexOf(active);
          if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
            return move(items[index + (event.key === 'ArrowLeft' ? -1 : 1)]);
          }
          if (event.key === 'ArrowUp') return toolbar === top ? move() : enterToolbar();
          if (event.key === 'ArrowDown' || event.key === 'Escape' || event.key === 'BrowserBack') {
            const origin = toolbarOrigins.get(toolbar);
            const content = toolbar.getAttribute('data-browse-toolbar') === 'results'
              ? result : toolbar.closest('[data-browse-pane]') ?? category ?? result ?? main;
            const fallback = content && controls(content).find(item => !item.closest('[data-browse-toolbar]') && !item.hasAttribute('data-list-config'));
            const resultsFallback = toolbar !== libraryTabs && libraryTabs
              ? controls(libraryTabs).find(item => item.getAttribute('aria-pressed') === 'true') : undefined;
            return move(origin?.isConnected && origin.getClientRects().length ? origin : resultsFallback ?? fallback ?? sidebarEntry);
          }
        }

        if (axis && (category || libraryTabs) && sidebar?.contains(active)) {
          if (event.key === 'ArrowRight') return enterPane(category ?? result);
          if (event.key === 'ArrowLeft') return move();
          return move(directionalTarget(active, controls(sidebar), axis));
        }

        if (axis && pane && !main?.querySelector('.fixture-fullscreen')) {
          const kind = pane.dataset.browsePane;
          const items = controls(pane).filter(item => !item.closest('[data-browse-toolbar]'));
          const [horizontal, vertical] = axis;
          if (kind === 'library') {
            const row = active.closest('.row');
            const rowControl = row?.querySelector<HTMLElement>('.row-main') ?? active;
            if (horizontal) {
              if (row && (horizontal > 0 || active !== rowControl)) {
                const rowItems = controls(row);
                return move(rowItems[rowItems.indexOf(active) + horizontal]);
              }
              return move(sidebarEntry);
            }
            const rows = items.filter(item => item.matches('.row-main') || !item.closest('.row'));
            const index = rows.indexOf(rowControl);
            if (index === 0 && vertical < 0) {
              if (libraryTabs) {
                toolbarOrigins.set(libraryTabs, rowControl);
                const tabs = controls(libraryTabs);
                return move(tabs.find(item => item.getAttribute('aria-pressed') === 'true') ?? tabs[0]);
              }
              return enterToolbar();
            }
            return move(rows[index + vertical]);
          }
          if (kind === 'categories' || kind === 'subscriptions' || kind === 'channels') {
            if (horizontal) {
              if (active.hasAttribute('data-list-config')) return move();
              if (kind === 'channels') {
                if (horizontal > 0) return enterPane(preview);
                const origin = paneOrigins.get(pane);
                if (origin && category?.contains(origin)) return move(origin);
                return enterPane(category);
              }
              return horizontal < 0 ? move(sidebarEntry) : enterPane(result);
            }
            const index = items.indexOf(active);
            if (index === 0 && vertical < 0) return kind === 'subscriptions' ? move() : enterToolbar();
            return move(items[index + vertical]);
          }

          const next = directionalTarget(active, items, axis, !!horizontal);
          if (next) return move(next);
          if (horizontal < 0) {
            const parent = kind === 'preview' ? result : category;
            const origin = paneOrigins.get(pane);
            if (origin && parent?.contains(origin)) return move(origin);
            return enterPane(parent);
          }
          if (vertical < 0) return enterToolbar(pane.querySelector('[data-browse-toolbar]') ?? top);
          return move();
        }
      }

      if (!axis) return;
      if (active instanceof HTMLInputElement && (active.type === 'search' || active.type === 'text' || active.type === 'range') && axis[0]) return;
      if (active instanceof HTMLSelectElement) return;
      const candidates = controls(dialog ?? document);
      const best = candidates.includes(active) ? directionalTarget(active, candidates, axis) : candidates[0];
      if (best) {
        event.preventDefault();
        best.focus();
      }
    }
    window.addEventListener('keydown', navigate);
    return () => window.removeEventListener('keydown', navigate);
  }, []);
}
