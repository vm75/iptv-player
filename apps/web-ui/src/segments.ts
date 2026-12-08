export interface Segment {
  startMs: number;
  endMs: number;
}

export function normalizeSegments(input: readonly Segment[], durationMs: number): Segment[] {
  if (!Number.isFinite(durationMs) || durationMs <= 0) return [];
  const ordered = input
    .filter(segment => Number.isFinite(segment.startMs) && Number.isFinite(segment.endMs))
    .map(segment => ({ startMs: Math.max(0, segment.startMs), endMs: Math.min(durationMs, segment.endMs) }))
    .filter(segment => segment.endMs > segment.startMs)
    .sort((a, b) => a.startMs - b.startMs);
  const merged: Segment[] = [];
  for (const segment of ordered) {
    const last = merged.at(-1);
    if (last && segment.startMs <= last.endMs) last.endMs = Math.max(last.endMs, segment.endMs);
    else merged.push(segment);
  }
  return merged;
}

export function createSegmentSkipper(segments: readonly Segment[]) {
  let skipped: Segment | undefined;
  let bypass: Segment | undefined;
  let awaitingUndoSeek = false;
  return {
    sample(positionMs: number, playing: boolean): Segment | undefined {
      const active = segments.find(segment => positionMs >= segment.startMs && positionMs < segment.endMs);
      if (awaitingUndoSeek) {
        if (active !== bypass) return;
        awaitingUndoSeek = false;
      }
      if (active !== bypass) bypass = undefined;
      if (skipped && active !== skipped) skipped = undefined;
      if (!playing || !active || active === skipped || active === bypass) return;
      skipped = active;
      return active;
    },
    undo(startMs: number): number | undefined {
      bypass = segments.find(segment => segment.startMs === startMs);
      awaitingUndoSeek = !!bypass;
      return bypass?.startMs;
    },
  };
}
