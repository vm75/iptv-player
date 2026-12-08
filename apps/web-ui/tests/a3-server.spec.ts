import { expect, test } from '@playwright/test';
import type { PlayerCommand, PlayerState } from '../src/contracts';

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as any;
    const requests: any[] = [], commands: any[] = [];
    let favorite = false;
    const movie = () => ({ kind: 'movie', id: 'm/1', title: 'Authorized test movie', parent: null, position: 43, watched: false, favorite });
    const series = { kind: 'series', id: 's1', title: 'Authorized test series', parent: null, position: 0, watched: false, favorite: false };
    const channel = { kind: 'live', id: 'l1', title: 'Authorized test channel', parent: null, position: 0, watched: false, favorite: false };
    w.a3Test = { requests, commands, emit(generation: number, patch: Partial<PlayerState>) {
      w.stalkerTv.onmessage?.(new MessageEvent('message', { data: JSON.stringify({ generation, state: {
        status: 'playing', positionMs: 47000, durationMs: 100000, bufferedMs: 50000,
        playWhenReady: true, seekable: true, audio: [], subtitles: [], muted: false, rate: 1, aspect: 'fit', ...patch
      } }) }));
    }, event(topic: string) {
      w.stalkerServer.onmessage?.(new MessageEvent('message', { data: JSON.stringify({ event: { topic } }) }));
    } };
    w.stalkerTv = { postMessage(message: string) { commands.push(JSON.parse(message)); } };
    w.stalkerServer = { postMessage(raw: string) {
      const request = JSON.parse(raw);
      requests.push(request);
      const reply = (value: unknown) => queueMicrotask(() => w.stalkerServer.onmessage?.(new MessageEvent('message', {
        data: JSON.stringify({ requestId: request.requestId, value })
      })));
      if (request.type === 'list' || request.type === 'save') {
        reply([{ id: 'grant', label: 'Test grant', url: 'https://example.test' }]); return;
      }
      if (request.type !== 'request') { reply({}); return; }
      const url = new URL(request.path, 'https://example.test');
      const path = url.pathname.replace('/api/v1/', '');
      const kind = url.searchParams.get('kind');
      let data: any = {};
      let status = 200;
      if (path === 'health') data = { api: 1, status: 'ready' };
      else if (path === 'portals') data = [{ id: 'test', label: 'Test portal' }];
      else if (path === 'profiles') data = [{ id: 1, account: 'test', client: 'tv', name: 'Test profile' }];
      else if (path === 'history') data = url.searchParams.get('view') === 'resume' ? [{ item: movie(), episode: null }] : [];
      else if (path === 'categories') data = [{ id: 'one', name: 'Test category', hidden: false }];
      else if (path === 'catalog') data = { items: [kind === 'movie' ? movie() : kind === 'series' ? series : channel], limit: 100 };
      else if (path === 'details') data = { details: 'Real API description' };
      else if (path === 'watch') data = kind === 'series' ? series : movie();
      else if (path === 'series') data = { complete: true, episodes: [{ season: 'season/1', id: 'episode/1', title: 'Real episode', position: 0, watched: false }] };
      else if (path === 'epg') data = { programs: [{ start: 1700000000, end: 1700003600, title: 'Real program' }], refresh_failed: false };
      else if (path === 'search') data = { items: [movie(), series, channel], limit: 100 };
      else if (path === 'favorites') {
        if (request.method === 'PUT') { favorite = request.body.value; data = { updated: true }; }
        else data = favorite ? [movie()] : [];
      }
      else if (path === 'playback') data = { id: 7, url: 'https://media.example.test/movie.mp4', user_agent: 'Test media agent', resume: 43, lease_seconds: 120 };
      else if (path === 'playback/7') data = { updated: true, closed: true };
      else { status = 404; data = { error: { code: 'not_found' } }; }
      reply({ status, data });
    } };
    localStorage.setItem('stalker-active-grant', 'grant');
  });
});

test('native A3 uses server data, sends favorite, and resumes and closes a lease', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Authorized test movie', { exact: true })).toBeVisible();
  await expect(page.getByText('Oppenheimer')).toHaveCount(0);
  await page.getByRole('link', { name: 'Movies', exact: true }).click();
  await page.getByRole('button', { name: 'Add Authorized test movie to favorites' }).click();
  await expect(page.getByRole('button', { name: 'Remove Authorized test movie from favorites' })).toBeVisible();
  await page.getByRole('button', { name: /Authorized test movie Resume at/ }).click();
  await expect(page.getByText('Real API description')).toBeVisible();
  await page.getByRole('button', { name: 'Resume', exact: true }).click();
  const commands = () => page.evaluate(() => (window as any).a3Test.commands);
  await expect.poll(commands).toContainEqual(expect.objectContaining({ type: 'load', media: expect.objectContaining({
    url: 'https://media.example.test/movie.mp4', resumeMs: 43000, userAgent: 'Test media agent', serverLease: true
  }) }));
  const loaded = (await commands()).find((command: PlayerCommand & { generation: number }) => command.type === 'load');
  await page.evaluate(generation => (window as any).a3Test.emit(generation, {}), loaded.generation);
  await page.getByRole('button', { name: 'Forward 10 seconds' }).click();
  await expect.poll(commands).toContainEqual(expect.objectContaining({ type: 'seekBy', value: 10000 }));
  await page.getByRole('button', { name: 'Back', exact: true }).click();
  const requests = () => page.evaluate(() => (window as any).a3Test.requests);
  await expect.poll(requests).toContainEqual(expect.objectContaining({ method: 'PUT', path: '/api/v1/playback/7',
    body: expect.objectContaining({ position: 47, duration: 100 }) }));
  await expect.poll(requests).toContainEqual(expect.objectContaining({ method: 'DELETE', path: '/api/v1/playback/7' }));
});

test('server search, series and live guide are not fixture data', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('link', { name: 'Search', exact: true }).click();
  await page.getByRole('searchbox', { name: 'Search all media' }).fill('authorized');
  await expect(page.locator('.row-main').filter({ hasText: 'Authorized test series' })).toBeVisible();
  await page.locator('.row-main').filter({ hasText: 'Authorized test series' }).click();
  await expect(page.getByRole('button', { name: /Real episode/ })).toBeVisible();
  await page.getByRole('button', { name: /Real episode/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).a3Test.requests)).toContainEqual(expect.objectContaining({
    path: '/api/v1/playback', method: 'POST', body: { kind: 'series', id: 's1', season: 'season/1', episode: 'episode/1' }
  }));
  await page.getByRole('button', { name: 'Back', exact: true }).click();
  await page.getByRole('link', { name: 'Live TV', exact: true }).click();
  await page.getByRole('button', { name: /Authorized test channel/ }).first().click();
  await expect(page.getByText('Real program')).toBeVisible();
  await page.evaluate(() => (window as any).a3Test.event('offline'));
  await expect(page.getByText('Server offline')).toBeVisible();
  await page.evaluate(() => (window as any).a3Test.event('resync'));
  await expect(page.getByText('Server connected')).toBeVisible();
});
