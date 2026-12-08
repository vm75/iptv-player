import { useEffect } from 'react';

const selector = 'button:not(:disabled),a[href],summary,input:not(:disabled),select:not(:disabled),[tabindex="0"]';

export function useDirectionalFocus() {
  useEffect(() => {
    function navigate(event: KeyboardEvent) {
      const axis = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[event.key];
      if (!axis || event.altKey || event.ctrlKey || event.metaKey) return;
      const active = document.activeElement;
      if (active instanceof HTMLInputElement && (active.type === 'search' || active.type === 'text' || active.type === 'range') && axis[0]) return;
      if (active instanceof HTMLSelectElement) return;
      const surface = document.querySelector('dialog[open]') ?? document;
      const candidates = [...surface.querySelectorAll<HTMLElement>(selector)].filter(element => element.getClientRects().length && getComputedStyle(element).visibility === 'visible');
      if (!(active instanceof HTMLElement) || !candidates.includes(active)) {
        candidates[0]?.focus();
        event.preventDefault();
        return;
      }
      const source = active.getBoundingClientRect();
      const x = source.x + source.width / 2;
      const y = source.y + source.height / 2;
      const [dx, dy] = axis;
      const scored = candidates.filter(candidate => candidate !== active).map(candidate => {
        const target = candidate.getBoundingClientRect();
        const tx = target.x + target.width / 2 - x;
        const ty = target.y + target.height / 2 - y;
        const ahead = tx * dx + ty * dy;
        const cross = Math.abs(tx * dy + ty * dx);
        const gap = dx
          ? Math.max(0, target.top - source.bottom, source.top - target.bottom)
          : Math.max(0, target.left - source.right, source.left - target.right);
        return { candidate, score: ahead > 4 ? ahead + cross * .65 + gap * 2.5 : Infinity };
      }).sort((a, b) => a.score - b.score);
      const best = scored[0];
      if (best && Number.isFinite(best.score)) {
        event.preventDefault();
        best.candidate.focus();
      }
    }
    window.addEventListener('keydown', navigate);
    return () => window.removeEventListener('keydown', navigate);
  }, []);
}
