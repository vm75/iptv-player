import { ServerApi, type ServerEvent, type Transport } from './server-api';
import type { SavedGrant, ServerBridge } from './server-bridge';

type Grant = SavedGrant & { token: string };
const key = 'stalker-browser-grants';

export class BrowserServer implements ServerBridge {
  readonly platform = 'browser';
  private socket?: WebSocket;
  private retry?: number;
  private listeners = new Set<(event: ServerEvent) => void>();

  private grants(): Grant[] {
    const stored = sessionStorage.getItem(key);
    return stored ? JSON.parse(stored) as Grant[] : [];
  }

  private write(grants: Grant[]) {
    sessionStorage.setItem(key, JSON.stringify(grants));
  }

  private emit(event: ServerEvent) {
    for (const listener of this.listeners) listener(event);
  }

  async openExternal(_grantId: string, url: string) {
    const target = new URL(url);
    const watch = target.origin === 'https://www.youtube.com' && target.pathname === '/watch' && /^[a-zA-Z0-9_-]{11}$/.test(target.searchParams.get('v') ?? '') && [...target.searchParams.keys()].length === 1;
    const authorize = target.origin === location.origin && target.pathname === '/api/v1/youtube/authorize' && /^[a-zA-Z0-9_-]{43}$/.test(target.searchParams.get('state') ?? '') && [...target.searchParams.keys()].length === 1;
    if ((!watch && !authorize) || target.username || target.password || target.hash) throw new Error('Invalid external destination');
    // Same-tab navigation is not subject to asynchronous popup blocking.
    window.location.assign(target.href);
  }
  async list(): Promise<SavedGrant[]> {
    return this.grants().map(({ token: _token, ...grant }) => grant);
  }

  async save(label: string, _url: string, token: string, allowHttpMedia = false) {
    if (!window.isSecureContext) throw new Error('Open this server over trusted HTTPS.');
    const api = new ServerApi(this.authorized(token.trim()));
    await api.portals();
    this.write([...this.grants(), { id: crypto.randomUUID(), label: label.trim(),
      url: location.origin, token: token.trim(), allowHttpMedia }]);
    return this.list();
  }

  async remove(id: string) {
    this.write(this.grants().filter(grant => grant.id !== id));
    return this.list();
  }

  async setMediaPolicy(id: string, allowHttpMedia: boolean) {
    this.write(this.grants().map(grant => grant.id === id ? { ...grant, allowHttpMedia } : grant));
    return this.list();
  }

  transport(id: string, profileId?: number): Transport {
    return this.authorized(this.grants().find(grant => grant.id === id)?.token, profileId);
  }

  private authorized(token?: string, profileId?: number): Transport {
    const authorizedHeaders = () => {
      const headers = new Headers();
      if (token) headers.set('Authorization', 'Bearer ' + token);
      if (profileId !== undefined) headers.set('X-Profile-ID', String(profileId));
      return headers;
    };
    return {
      async artwork(path, signal) {
        const response = await fetch(path, { headers: authorizedHeaders(), signal,
          mode: 'same-origin', credentials: 'omit', redirect: 'error' });
        if (!response.ok) throw new Error('Artwork unavailable');
        return response.blob();
      },
      async request(method, path, body, idempotencyKey) {
        const headers = authorizedHeaders();
        if (idempotencyKey) headers.set('Idempotency-Key', idempotencyKey);
        if (body) headers.set('Content-Type', 'application/json');
        let response: Response;
        try {
          response = await fetch(path, {
            method, headers, keepalive: method === 'DELETE' || (method === 'PUT' && path.startsWith('/api/v1/youtube/progress/')), body: body ? JSON.stringify(body) : undefined,
            mode: 'same-origin', credentials: 'omit', redirect: 'error', cache: 'no-store',
            signal: AbortSignal.timeout(120_000),
          });
        } catch {
          throw new Error('Server unavailable. Check the connection and retry.');
        }
        return { status: response.status, data: await response.json().catch(() => undefined) };
      },
    };
  }

  async connectEvents(id: string, profileId?: number) {
    void this.disconnectEvents();
    const token = this.grants().find(grant => grant.id === id)?.token;
    if (!token) { this.emit({ topic: 'unauthorized' }); return; }

    const url = new URL('/api/v1/browser/events', location.href);
    url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
    let delay = 1000;
    const connect = () => {
      const socket = new WebSocket(url);
      this.socket = socket;
      socket.addEventListener('open', () => {
        if (this.socket === socket) socket.send(JSON.stringify({ token, profile_id: profileId }));
      });
      socket.addEventListener('message', ({ data }) => {
        if (this.socket !== socket) return;
        try {
          const event: ServerEvent = JSON.parse(data);
          if (event.topic === 'resync') delay = 1000;
          this.emit(event);
        } catch { /* Ignore malformed notifications. */ }
      });
      socket.addEventListener('close', event => {
        if (this.socket !== socket) return;
        this.socket = undefined;
        if (event.code === 1008) this.emit({ topic: 'unauthorized' });
        else {
          this.emit({ topic: 'offline' });
          this.retry = window.setTimeout(connect, delay);
          delay = Math.min(delay * 2, 30_000);
        }
      });
    };
    connect();
  }

  async disconnectEvents() {
    window.clearTimeout(this.retry);
    const prior = this.socket;
    this.socket = undefined;
    prior?.close();
  }

  subscribe(listener: (event: ServerEvent) => void) {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  }
}
