import { expect, test, type Page } from '@playwright/test';

const token = 'a'.repeat(64);

async function signIn(page: Page, secret = token) {
  await page.goto('/');
  await page.getByLabel('Connection label').fill('Test grant');
  await page.getByLabel('Client token').fill(secret);
  await page.getByRole('button', { name: 'Connect', exact: true }).click();
}

test('serves the real application, authenticates events and keeps the grant on tab reload', async ({ page, request }) => {
  const root = await request.get('/');
  expect(root.headers()['content-security-policy']).toContain("script-src 'self'");
  expect((await request.get('/assets/missing.js')).status()).toBe(404);
  const wrongOrigin = await request.get('/api/v1/browser/events', { headers: {
    Origin: 'https://example.invalid', Connection: 'Upgrade', Upgrade: 'websocket',
    'Sec-WebSocket-Version': '13', 'Sec-WebSocket-Key': 'dGhlIHNhbXBsZSBub25jZQ==',
  } });
  expect(wrongOrigin.status()).toBe(403);
  await signIn(page, 'x'.repeat(64));
  await expect(page.getByRole('alert')).toHaveText('Invalid server grant');
  await page.getByLabel('Client token').fill(token);
  await page.getByRole('button', { name: 'Connect', exact: true }).click();
  await expect(page.getByText('Server connected')).toBeVisible();
  await page.reload();
  await expect(page.getByText('Server connected')).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Home', exact: true })).toBeVisible();
  expect(await page.evaluate(secret => JSON.stringify(localStorage).includes(secret), token)).toBe(false);
  const closeCode = await page.evaluate(async () => {
    const socket = new WebSocket('ws://' + location.host + '/api/v1/browser/events');
    socket.addEventListener('open', () => socket.send(JSON.stringify({ token: 'invalid' })));
    return await new Promise<number>(resolve => socket.addEventListener('close', event => resolve(event.code)));
  });
  expect(closeCode).toBe(1008);

  await page.getByRole('link', { name: 'Settings' }).click();
  await page.getByRole('button', { name: 'Profile Management' }).click();
  await page.getByRole('button', { name: 'Add profile' }).click();
  await page.getByRole('textbox', { name: 'Profile name', exact: true }).fill('Cinema');
  await page.getByRole('button', { name: 'Save' }).click();
  await expect(page.getByText('Cinema', { exact: true }).last()).toBeVisible();
  await page.getByRole('button', { name: 'Cinema Switch profile', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Home', exact: true })).toBeVisible();
  await page.reload();
  await expect(page.getByRole('button', { name: 'Cinema' }).first()).toBeVisible();
});

test('browses real catalogs with mouse and keyboard, then plays and closes a media lease', async ({ page, request }) => {
  await signIn(page, 'b'.repeat(64));
  await expect(page.getByText('Server connected')).toBeVisible();
  await page.getByRole('link', { name: 'Movies' }).click();
  const movie = page.getByRole('button', { name: 'Movie', exact: true });
  await expect(movie).toBeVisible();
  await expect.poll(() => movie.locator('img').evaluate(image => image.naturalWidth)).toBeGreaterThan(0);
  expect((await request.get('/api/v1/browser/artwork?kind=movie&id=7')).status()).toBe(401);
  expect((await request.get('/api/v1/browser/artwork?kind=movie&id=unknown', {
    headers: { Authorization: 'Bearer ' + 'b'.repeat(64) },
  })).status()).toBe(404);
  await page.getByRole('button', { name: /^Sort:/ }).click();
  await page.getByRole('button', { name: 'Last update (newest first)' }).click();
  await page.getByRole('checkbox', { name: 'Pin favorites' }).uncheck();
  await movie.focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { name: 'Movie', exact: true }).first()).toBeVisible();
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  const video = page.locator('video');
  await expect.poll(() => video.evaluate(element => element.currentTime)).toBeGreaterThan(0);
  const stream = new URL(await video.evaluate(element => element.currentSrc));
  expect(stream.pathname).toMatch(/^\/api\/v1\/browser\/stream\/reader\/[a-f0-9]{64}$/);
  const partial = await request.get(stream.pathname, { headers: { Range: 'bytes=0-31' } });
  expect(partial.status()).toBe(206);
  expect(await partial.body()).toHaveLength(32);
  await page.getByRole('button', { name: 'Pause' }).click();
  await expect.poll(() => video.evaluate(element => element.paused)).toBe(true);
  await page.getByRole('button', { name: 'Forward 10 seconds' }).click();
  await expect.poll(() => video.evaluate(element => element.currentTime)).toBeGreaterThan(10);
  const released = page.waitForResponse(response => response.request().method() === 'DELETE' && /\/api\/v1\/playback\/\d+$/.test(response.url()));
  await page.getByRole('button', { name: 'Back', exact: true }).click();
  expect((await released).ok()).toBe(true);
  expect((await request.get(stream.pathname)).status()).toBe(404);

  await page.getByRole('link', { name: 'TV Series' }).click();
  await page.getByRole('button', { name: 'Series', exact: true }).click();
  await page.getByRole('button', { name: /Episode 7/ }).click();
  // A positive stored position makes the episode eligible for Continue Watching.
  await expect.poll(() => video.evaluate(element => element.currentTime)).toBeGreaterThan(1.2);
  const episodeReleased = page.waitForResponse(response => response.request().method() === 'DELETE' && /\/api\/v1\/playback\/\d+$/.test(response.url()));
  await page.getByRole('button', { name: 'Back', exact: true }).click();
  expect((await episodeReleased).ok()).toBe(true);
  await page.getByRole('link', { name: 'Home' }).click();
  for (const shelf of ['Continue Watching', 'Watch Next']) {
    const episode = page.getByRole('region', { name: shelf }).getByRole('button', { name: /Episode 7/ });
    await episode.scrollIntoViewIfNeeded();
    await expect.poll(() => episode.locator('img').evaluate(image => image.naturalWidth)).toBeGreaterThan(0);
  }
});

test('live preview expands and returns to the focused row with the same lease', async ({ page, request }) => {
  let segment: string | undefined;
  page.on('response', response => { if (response.url().includes('?part=') && response.headers()['content-type'] === 'video/mp2t') segment = response.url(); });
  await signIn(page, 'b'.repeat(64));
  await expect(page.getByText('Server connected')).toBeVisible();
  await page.getByRole('link', { name: 'Live TV' }).click();
  const channel = page.locator('.channel-list').getByRole('button', { name: 'News', exact: true });
  await expect(channel).toBeVisible();
  const video = page.locator('video');
  await expect.poll(() => video.evaluate(element => element.currentTime)).toBeGreaterThan(0);
  if (process.env.IPTV_BROWSER_TEST_FORMAT !== 'webm') expect(segment).toBeTruthy();
  const conflict = await request.post('/api/v1/browser/playback', {
    headers: { Authorization: 'Bearer ' + token }, data: { kind: 'movie', id: '7' },
  });
  expect(conflict.status()).toBe(429);
  expect((await conflict.json()).error.code).toBe('playback_active');
  const stream = await video.evaluate(element => element.currentSrc);
  await expect(page.getByRole('button', { name: 'Pause' })).toHaveCount(0);
  await channel.click();
  await expect(page.getByRole('button', { name: 'Exit fullscreen' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(channel).toBeFocused();
  await expect(page.getByRole('button', { name: 'Exit fullscreen' })).toHaveCount(0);
  expect(await video.evaluate(element => element.currentSrc)).toBe(stream);
  const released = page.waitForResponse(response => response.request().method() === 'DELETE' && /\/api\/v1\/playback\/\d+$/.test(response.url()));
  await page.getByRole('link', { name: 'Home' }).click();
  expect((await released).ok()).toBe(true);
  if (segment) expect((await request.get(segment)).status()).toBe(404);
});

test('keeps the catalog navigable on a narrow viewport', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await signIn(page);
  await page.getByRole('button', { name: 'Open navigation' }).click();
  await page.getByRole('link', { name: 'Search' }).click();
  await page.getByRole('searchbox').fill('Movie');
  await expect(page.getByRole('button', { name: /^Movie/ }).last()).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});

test('YouTube is explicitly unavailable without server configuration; profile preferences persist', async ({ page, request }) => {
  await signIn(page);
  await expect(page.getByText('Server connected')).toBeVisible();
  await page.getByRole('link', { name: 'YouTube', exact: true }).click();
  await expect(page.getByText('YouTube must be configured on the server for this owner connection.')).toBeVisible();
  await page.getByRole('button', { name: 'YouTube Settings' }).click();
  await expect(page.getByRole('button', { name: 'Connect Google' })).toBeDisabled();
  await expect(page.getByLabel('Include YouTube in Continue Watching')).toBeDisabled();
  const sponsor = page.getByLabel('Sponsors', { exact: true });
  await expect(sponsor).toBeEnabled();
  await sponsor.check();
  const prefs = await request.get('/api/v1/youtube/preferences', { headers: { Authorization: 'Bearer ' + token } });
  expect((await prefs.json()).categories).toContain('sponsor');
  await page.reload();
  await page.getByRole('link', { name: 'Settings' }).click();
  await page.getByRole('button', { name: 'YouTube', exact: true }).click();
  await expect(page.getByLabel('Sponsors', { exact: true })).toBeChecked();
  await page.getByRole('link', { name: 'YouTube', exact: true }).click();
  await page.getByRole('button', { name: 'Link with TV code' }).click();
  await expect(page.getByText('Media Player is not a supported YouTube TV-code receiver.')).toBeVisible();
});

test('official embedded YouTube receives no grant and saves only trusted playback samples', async ({ page, baseURL }) => {
  const appOrigin = new URL(baseURL!).origin;
  const playerOrigin = 'https://player.example.test';
  const video = { id:'abcdefghijk', title:'Embedded test video', channel:'Fixture channel', published:'2026-12-01T00:00:00Z' };
  const samples: unknown[] = [];
  await page.route(url => url.origin === appOrigin && url.pathname === '/', async route => {
    const response = await route.fetch();
    await route.fulfill({ response, headers: { ...response.headers(), 'content-security-policy': response.headers()['content-security-policy'] + '; frame-src ' + playerOrigin } });
  });
  await page.route('**/api/v1/youtube/**', async route => {
    const path = new URL(route.request().url()).pathname.split('/youtube/')[1];
    if (path === 'status') return route.fulfill({json:{configured:true,connected:true,playback:'official_handoff',automatic_skip:false,tv_code:false,embed_origin:playerOrigin}});
    if (path === 'preferences') return route.fulfill({json:{categories:[],include_next:true,include_resume:true}});
    if (path === 'videos') return route.fulfill({json:{items:[video]}});
    if (path === 'subscriptions' || path === 'queue' || path === 'progress') return route.fulfill({json:{items:[]}});
    if (path === 'progress/abcdefghijk') {
      if (route.request().method() === 'PUT') { samples.push(route.request().postDataJSON()); return route.fulfill({json:{updated:true}}); }
      return route.fulfill({json:{position:12,duration:100,finished:false}});
    }
    return route.fulfill({status:404,json:{error:{message:'Not found'}}});
  });
  await page.route(playerOrigin + '/youtube-embed?*', async route => {
    const url = new URL(route.request().url());
    expect([...url.searchParams.keys()].sort()).toEqual(['session','start','v']);
    expect(url.searchParams.get('v')).toBe(video.id);
    expect(url.searchParams.get('start')).toBe('12');
    expect(route.request().headers()['authorization']).toBeUndefined();
    const send = { type:'youtube-player',session:url.searchParams.get('session'),status:'playing',positionMs:42000,durationMs:100000 };
    await route.fulfill({contentType:'text/html',body:'<button id="sample">Sample playback</button><script>document.getElementById("sample").onclick=()=>parent.postMessage('+JSON.stringify(send)+','+JSON.stringify(appOrigin)+')</script>'});
  });
  await signIn(page);
  await page.getByRole('link',{name:'YouTube',exact:true}).click();
  await page.getByRole('button',{name:/Embedded test video/}).click();
  await page.getByRole('button',{name:'Play internally'}).click();
  const frame = page.locator('iframe[title="Embedded test video — YouTube"]');
  await expect(frame).toBeVisible();
  const session = new URL((await frame.getAttribute('src'))!).searchParams.get('session');
  await page.evaluate(session => window.postMessage({type:'youtube-player',session,status:'ended',positionMs:100000,durationMs:100000},location.origin),session);
  await page.frameLocator('iframe[title="Embedded test video — YouTube"]').getByRole('button',{name:'Sample playback'}).click();
  await page.getByRole('button',{name:'Back',exact:true}).click();
  await expect.poll(()=>samples).toEqual([{position:42,duration:100,finished:false}]);
});
