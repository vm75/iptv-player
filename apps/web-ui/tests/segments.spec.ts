import { expect, test } from '@playwright/test';
import { createSegmentSkipper, normalizeSegments } from '../src/segments';

test('segment skip uses valid merged ranges, ignores pause and allows undo', () => {
  const segments = normalizeSegments([
    { startMs: 18_000, endMs: 19_000 },
    { startMs: 4_000, endMs: 8_000 },
    { startMs: 6_000, endMs: 10_000 },
    { startMs: 35_000, endMs: 42_000 },
    { startMs: 20_000, endMs: 10_000 },
    { startMs: 0, endMs: Infinity },
  ], 36_000);
  expect(segments).toEqual([
    { startMs: 4_000, endMs: 10_000 },
    { startMs: 18_000, endMs: 19_000 },
    { startMs: 35_000, endMs: 36_000 },
  ]);
  const skipper = createSegmentSkipper(segments);
  expect(skipper.sample(4_500, false)).toBeUndefined();
  expect(skipper.sample(4_500, true)).toEqual(segments[0]);
  expect(skipper.sample(4_600, true)).toBeUndefined();
  expect(skipper.sample(10_000, true)).toBeUndefined();
  expect(skipper.undo(4_000)).toBe(4_000);
  expect(skipper.sample(10_100, true)).toBeUndefined();
  expect(skipper.sample(4_000, true)).toBeUndefined();
  expect(skipper.sample(5_000, true)).toBeUndefined();
  expect(skipper.sample(17_000, true)).toBeUndefined();
  expect(skipper.sample(18_200, true)).toEqual(segments[1]);
  expect(skipper.sample(30_000, true)).toBeUndefined();
  expect(skipper.sample(5_000, true)).toEqual(segments[0]);
});
