import { ServerApi, type ServerEvent, type Transport } from './server-api';
import { adultSessionAccess, type SavedGrant, type ServerBridge } from './server-bridge';

type Grant = SavedGrant & { token: string };
const key = 'media-hub-browser-grants';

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
    if (!watch || target.username || target.password || target.hash) throw new Error('Invalid external destination');
    const tab = window.open('about:blank', '_blank');
    if (!tab) throw new Error('Allow pop-ups to open YouTube.');
    tab.opener = null;
    tab.location.replace(target.href);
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

  async login(label: string, _url: string, client: string, password: string, allowHttpMedia = false) {
    if (!window.isSecureContext) throw new Error('Open this server over trusted HTTPS.');
    const result = await this.authorized().request('POST','/api/v1/login',{ client, password });
    const token = (result.data as { token?: string } | undefined)?.token;
    if (result.status === 429) throw new Error('Too many login attempts. Try again shortly.');
    if (result.status !== 200 || !token || !/^[0-9a-f]{64}$/.test(token)) throw new Error('Login failed. Check client ID and password.');
    return this.save(label, location.origin, token, allowHttpMedia);
  }

  async remove(id: string) {
    const token = this.grants().find(grant => grant.id === id)?.token;
    if (token) {
      try { await this.authorized(token).request('DELETE','/api/v1/login'); } catch { /* Forget local session even when offline. */ }
    }
    this.write(this.grants().filter(grant => grant.id !== id));
    return this.list();
  }

  async setMediaPolicy(id: string, allowHttpMedia: boolean) {
    this.write(this.grants().map(grant => grant.id === id ? { ...grant, allowHttpMedia } : grant));
    return this.list();
  }

  transport(id: string, profileId?: number): Transport {
    return this.authorized(this.grants().find(grant => grant.id === id)?.token, profileId, id);
  }

  private authorized(token?: string, profileId?: number, grantId?: string): Transport {
    const session = grantId ? adultSessionAccess(grantId, profileId) : undefined;
    const authorizedHeaders = () => {
      const headers = new Headers();
      if (token) headers.set('Authorization', 'Bearer ' + token);
      if (profileId !== undefined) headers.set('X-Profile-ID', String(profileId));
      const adult = session?.getAdultSession();
      if (adult) headers.set('X-Adult-Session', adult);
      return headers;
    };
    return {
      ...session,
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
            method, headers, keepalive: method === 'DELETE', body: body ? JSON.stringify(body) : undefined,
            mode: 'same-origin', credentials: 'omit', redirect: 'error', cache: 'no-store',
            // Firefox follows the document's no-referrer policy by sending
            // Origin: null on same-origin writes. Auth endpoints reject that.
            // Override only these same-origin requests; never forward referrers
            // to external sites or relax the server's origin validation.
            referrerPolicy: 'same-origin',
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
