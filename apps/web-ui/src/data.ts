import type { CatalogSnapshot, DataAdapter } from './contracts';
import * as fixture from './fixture-catalog';

const assets = 'asset:///media/';
const snapshot: CatalogSnapshot = fixture;

export const data: DataAdapter = {
  catalog: () => snapshot,
  async resolvePlayback({ itemId, mode }, signal) {
    if (signal.aborted) throw new DOMException('Playback cancelled', 'AbortError');
    if (mode === 'youtube-player') return null;
    if (mode === 'live') {
      if (itemId === 'bbc') {
        return { id: itemId, kind: 'hls', url: 'https://storage.googleapis.com/shaka-demo-assets/angel-one-hls/hls.m3u8', loop: true };
      }
      return itemId === 'sky'
        ? { id: itemId, kind: 'hls', url: assets + 'sample.m3u8', loop: true }
        : { id: itemId, kind: 'mpeg-ts', url: assets + 'sample.ts', loop: true };
    }
    return {
      id: itemId, kind: 'progressive', url: assets + (itemId === 'dune2' ? 'sample-4k.mp4' : 'sample.mp4'), subtitles: [
        { url: assets + 'en.vtt', language: 'en', label: 'English' },
        { url: assets + 'es.vtt', language: 'es', label: 'Español' },
      ],
    };
  },
};
