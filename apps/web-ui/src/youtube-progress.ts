import type { PlayerState } from './contracts';
import type { ServerApi, YouTubeProgress } from './server-api';

/** Same profile-scoped checkpoint contract for either playback implementation. */
export class YouTubeProgressSession {
  private enabled = false;
  private played = false;
  private latest?: YouTubeProgress;
  private last = 0;
  private tail: Promise<unknown> = Promise.resolve();
  private saved?: string;
  constructor(private api: ServerApi, private id: string, private changed: () => void, private error: () => void) {}
  async open(): Promise<number> {
    await this.tail;
    this.enabled = false;
    this.latest = undefined;
    this.played = false;
    this.saved = undefined;
    this.last = performance.now();
    try {
      this.enabled = (await this.api.youtubePreferences()).include_resume === true;
      return this.enabled ? (await this.api.youtubeProgress(this.id)).position * 1000 : 0;
    } catch {
      this.error();
      return 0;
    }
  }
  sample(state: Pick<PlayerState,'status'|'positionMs'|'durationMs'>) {
    if (!this.enabled) return;
    if (state.status === 'playing') this.played = true;
    if (!this.played || !['playing','paused','ended','ready'].includes(state.status)) return;
    const duration = Math.floor(state.durationMs / 1000);
    if (!Number.isFinite(duration) || duration <= 0 || duration > 604800) return;
    const position = Math.min(duration, Math.max(0, Math.floor(state.positionMs / 1000)));
    if (!Number.isFinite(position)) return;
    this.latest = { position, duration, finished: state.status === 'ended' };
    if (this.latest.finished || performance.now() - this.last >= 15_000) void this.flush();
  }
  async flush() {
    if (!this.enabled || !this.latest) return;
    const value = { ...this.latest };
    const key = JSON.stringify(value);
    if (this.saved === key) { await this.tail; return; }
    this.saved = key;
    this.last = performance.now();
    this.tail = this.tail.catch(() => undefined).then(async () => {
      try { await this.api.setYouTubeProgress(this.id,value); this.changed(); }
      catch { if (this.saved === key) this.saved = undefined; this.error(); }
    });
    await this.tail;
  }
}
