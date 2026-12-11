import { expect, test, type Page } from '@playwright/test';

const token = 'a'.repeat(64);

async function signIn(page: Page, secret = token) {
  await page.goto('/');
  await page.getByLabel('Connection label').fill('Test grant');
  await page.getByLabel('Use legacy client token').check();
  await page.getByLabel('Client token', { exact: true }).fill(secret);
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
  await expect(page).toHaveTitle('Media Hub');
  await expect(page.getByRole('heading', { name: 'Connect to Media Hub server' })).toBeVisible();
  await expect(page.getByRole('alert')).toHaveText('Invalid server grant');
  await page.getByLabel('Client token', { exact: true }).fill(token);
  await page.getByRole('button', { name: 'Connect', exact: true }).click();
  await expect(page.getByText('Server connected')).toBeVisible();
  await page.reload();
  await expect(page.getByText('Server connected')).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Home', exact: true })).toBeVisible();
  await expect(page.locator('.sidebar-brand strong')).toHaveText('Media Hub');
  await expect.poll(() => page.locator('.sidebar-brand .brand-logo').evaluate((img: HTMLImageElement) => img.naturalWidth)).toBeGreaterThan(0);
  const iconUrl = await page.locator('link[rel="icon"]').getAttribute('href');
  expect(iconUrl).toMatch(/^\.?\/assets\/logo-.*\.png$/);
  const iconResponse = await request.get(new URL(iconUrl!, page.url()).pathname);
  expect(iconResponse.status()).toBe(200);
  expect(iconResponse.headers()['content-type']).toBe('image/png');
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
  const pin = page.getByRole('checkbox', { name: 'Pin favorites' });
  await pin.focus();
  await page.keyboard.press('ArrowRight');
  await expect(pin).toBeFocused();
  await movie.focus();
  await page.keyboard.press('ArrowRight');
  await expect(movie).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { name: 'Movie', exact: true }).first()).toBeVisible();
  await page.getByRole('button', { name: 'Play movie', exact: true }).click();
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
  await page.goBack();
  await expect(page).toHaveURL(/#details$/);
  expect((await released).ok()).toBe(true);
  expect((await request.get(stream.pathname)).status()).toBe(404);

  await page.getByRole('link', { name: 'TV Shows' }).click();
  await page.getByRole('button', { name: 'Series', exact: true }).click();
  await page.getByRole('button', { name: 'Episode 7', exact: true }).click();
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

test('browser Back and Forward restore routes and catalog state without adding entries', async ({page}) => {
  await signIn(page, 'b'.repeat(64));
  await expect(page.getByRole('heading', {name:'Home',exact:true})).toBeVisible();
  await expect(page).toHaveURL(/#home$/);
  const startLength = await page.evaluate(()=>history.length);
  await page.getByRole('link',{name:'Movies',exact:true}).click();
  await expect(page).toHaveURL(/#movies$/);
  await page.getByRole('checkbox',{name:'Pin favorites'}).uncheck();
  const movie=page.getByRole('button',{name:'Movie',exact:true});
  await movie.focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading',{name:'Movie',exact:true}).first()).toBeVisible();
  await expect(page).toHaveURL(/#details$/);
  await page.goBack();
  await expect(page).toHaveURL(/#movies$/);
  await expect(movie).toBeVisible();
  await expect(movie).toBeFocused();
  await expect(page.getByRole('checkbox',{name:'Pin favorites'})).not.toBeChecked();
  await page.goForward();
  await expect(page.getByRole('heading',{name:'Movie',exact:true}).first()).toBeVisible();
  await page.goBack();
  await page.goBack();
  await expect(page.getByRole('heading',{name:'Home',exact:true})).toBeVisible();
  expect(await page.evaluate(()=>history.length)).toBe(startLength+2);
  await page.goForward();
  await expect(page.getByRole('link',{name:'Movies',exact:true})).toHaveAttribute('aria-current','page');
  await page.getByRole('link',{name:'Search',exact:true}).click();
  await expect(page).toHaveURL(/#search$/);
  // A new navigation from an older entry replaces its forward branch.
  expect(await page.evaluate(()=>history.length)).toBe(startLength+2);
  await page.goBack();
  await expect(page).toHaveURL(/#movies$/);
  await page.goForward();
  await expect(page.getByRole('searchbox')).toBeVisible();
  await page.reload();
  await expect(page.getByRole('heading',{name:'Home',exact:true})).toBeVisible();
  await page.goBack();
  await expect(page.getByRole('heading',{name:'Home',exact:true})).toBeVisible();
});

test('live preview expands and returns to the focused row with the same lease', async ({ page, request }) => {
  let segment: string | undefined;
  page.on('response', response => { if (response.url().includes('?part=') && response.headers()['content-type'] === 'video/mp2t') segment = response.url(); });
  await signIn(page, 'b'.repeat(64));
  await expect(page.getByText('Server connected')).toBeVisible();
  await page.getByRole('link', { name: 'Live TV' }).click();
  const channel = page.locator('.channel-list').getByRole('button', { name: 'News', exact: true });
  await expect(channel).toBeVisible();
  await expect(page.getByRole('heading', { name: 'All Channels (1)' })).toBeVisible();
  await expect(channel.locator('.channel-number')).toHaveText('012');
  await expect(channel.locator('img')).toHaveClass(/is-loaded/);
  const video = page.locator('video');
  await expect.poll(() => video.evaluate(element => element.currentTime)).toBeGreaterThan(0);
  if (process.env.MEDIA_HUB_BROWSER_TEST_FORMAT !== 'webm') expect(segment).toBeTruthy();
  const conflict = await request.post('/api/v1/browser/playback', {
    headers: { Authorization: 'Bearer ' + token }, data: { kind: 'movie', id: '7' },
  });
  expect(conflict.status()).toBe(429);
  expect((await conflict.json()).error.code).toBe('playback_active');
  const stream = await video.evaluate(element => element.currentSrc);
  const previewControls = page.locator('.live-title');
  await expect(previewControls.getByRole('button', { name: 'Play channel', exact: true })).toBeVisible();
  for (const name of ['Pause', 'Play preview', 'Mute', 'Unmute']) {
    await expect(previewControls.getByRole('button', { name, exact: true })).toHaveCount(0);
  }
  await expect(page.getByRole('button', { name: 'Pause live TV' })).toHaveCount(0);
  await channel.click();
  await expect(previewControls.getByRole('button', { name: 'Play channel', exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Pause live TV' })).toHaveCount(0);
  await previewControls.getByRole('button', { name: 'Play channel', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Pause live TV' })).toBeVisible();
  const overlay = page.locator('.player-overlay');
  const unmute = overlay.getByRole('button', { name: 'Unmute', exact: true });
  const mute = overlay.getByRole('button', { name: 'Mute', exact: true });
  if (await video.evaluate(element => element.muted)) {
    await unmute.click();
  }
  await expect.poll(() => video.evaluate(element => element.muted)).toBe(false);
  await mute.click();
  await expect.poll(() => video.evaluate(element => element.muted)).toBe(true);
  await unmute.click();
  await expect.poll(() => video.evaluate(element => element.muted)).toBe(false);
  expect(await video.evaluate(element => element.currentSrc)).toBe(stream);
  await page.keyboard.press('Escape');
  await expect(previewControls.getByRole('button', { name: 'Play channel', exact: true })).toBeFocused();
  await expect(page.getByRole('button', { name: 'Pause live TV' })).toHaveCount(0);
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

test('YouTube external browser handoff uses a new tab and persists watched', async ({ page, context }) => {
  let watched = false;
  const video = { id: 'abcdefghijk', title: 'Browser YouTube upload', channel: 'Channel', published: '2026-01-01' };
  await page.route('**/api/v1/youtube/**', async route => {
    const path = new URL(route.request().url()).pathname;
    let data: unknown = { items: [] };
    if (path.endsWith('/status')) data = { configured: true, connected: true, can_manage: true, pending: false };
    if (path.endsWith('/videos')) data = { items: watched ? [] : [video] };
    if (path.endsWith('/watched')) { watched = true; data = { updated: true }; }
    await route.fulfill({ json: data });
  });
  await context.route('https://www.youtube.com/**', route => route.fulfill({ body: 'YouTube destination' }));
  await signIn(page);
  await page.getByRole('link', { name: 'YouTube', exact: true }).click();
  await expect(page.locator('.subscriptions')).toBeVisible();
  await expect(page.locator('.subscriptions input')).toHaveCount(0);
  await expect(page.locator('.subscriptions')).toHaveClass(/categories/);
  await expect(page.getByRole('searchbox',{name:'Search videos',exact:true})).toBeVisible();
  for(const width of [390,900,1440]){
    await page.setViewportSize({width,height:900});
    await expect.poll(() => page.evaluate(() => innerWidth)).toBe(width);
    await expect.poll(()=>page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth)).toBe(true);
  }
  const videoCard = page.getByText(video.title, { exact: true });
  await videoCard.click({ button: 'right' });
  const dialog = page.getByRole('dialog', { name: video.title });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByRole('button', { name: 'Play on YouTube', exact: true })).toBeVisible();
  await expect(dialog.getByRole('button', { name: 'Add to favorites', exact: true })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);
  const [target, watchedUpdate] = await Promise.all([
    page.waitForEvent('popup'),
    page.waitForResponse(response =>
      response.request().method() === 'PUT' && new URL(response.url()).pathname === '/api/v1/youtube/watched'),
    videoCard.click(),
  ]);
  await expect(target).toHaveURL('https://www.youtube.com/watch?v=abcdefghijk');
  // Return to the IPTV tab before checking its refreshed UI in Firefox.
  await target.close();
  expect(watchedUpdate.ok()).toBe(true);
  await expect(page.getByText('No videos found')).toBeVisible();
  expect(watched).toBe(true);
});

test('Watch Next YouTube context menu fits desktop and narrow browser screens', async ({page}) => {
  const channel = 'UC1234567890123456789012';
  const video = {id:'abcdefghijk',title:'Browser YouTube upload',channel:'Channel',channel_id:channel,published:'2026-01-01',automatic_next:true};
  let hidden=false;
  await page.route('**/api/v1/youtube/**', async route=>{
    const path=new URL(route.request().url()).pathname;
    let data:unknown={items:[]};
    if(path.endsWith('/status')) data={configured:true,connected:true,can_manage:true,pending:false};
    if(path.endsWith('/queue')) data={items:hidden?[]:[video]};
    if(path.endsWith('/watch-next')) {
      expect(route.request().postDataJSON()).toEqual({id:channel,action:'hide'});
      hidden=true;data={updated:true};
    }
    await route.fulfill({json:data});
  });
  await signIn(page);
  const card=page.getByRole('region',{name:'Watch Next'}).locator('.card-link', { hasText: 'Browser YouTube upload' });
  await expect(card).toBeVisible();
  await card.click({button:'right'});
  const dialog=page.getByRole('dialog',{name:video.title});
  await expect(dialog).toBeVisible();
  for(const width of [1440,390]){
    await page.setViewportSize({width,height:800});
    const fits=await dialog.evaluate(element=>{
      const box=element.getBoundingClientRect();
      const buttons=Array.from(element.querySelectorAll('footer button'));
      const first=buttons[0].getBoundingClientRect();
      return buttons.length===3 && buttons.every((button,i)=>{
        const r=button.getBoundingClientRect();
        return r.left>=box.left && r.right<=box.right && button.scrollWidth<=button.clientWidth+1 &&
          Math.abs(r.left-first.left)<2 && Math.abs(r.width-first.width)<2 &&
          (i===0 || r.top>=buttons[i-1].getBoundingClientRect().bottom);
      });
    });
    expect(fits).toBe(true);
  }
  await dialog.getByRole('button',{name:'Remove subscription from Watch Next'}).click();
  await expect(card).toHaveCount(0);
});

test('sets password from token-connected settings and signs in with the new password', async ({ page, request }) => {
  const originalToken = 'b'.repeat(64);
  const password = 'browser-fixture-password';
  await signIn(page, originalToken);
  await expect(page.getByText('Server connected')).toBeVisible();
  await page.getByRole('link', { name: 'Settings', exact: true }).click();
  await page.getByRole('button', { name: /^(Set|Reset) password$/ }).click();
  const dialog = page.getByRole('dialog', { name: /^(Set|Reset) password$/ });
  await expect(dialog.getByLabel('Client token', { exact: true })).toHaveCount(0);
  await dialog.getByLabel('New password', { exact: true }).fill(password);
  await dialog.getByLabel('Confirm password', { exact: true }).fill(password);
  await dialog.getByRole('button', { name: 'Save password', exact: true }).click();
  await expect(page.getByText('Password saved. Existing password sessions have been signed out.')).toBeVisible();
  await page.locator('.profile-control > button').click();
  await page.getByRole('button', { name: 'Choose connection', exact: true }).click();
  await page.getByLabel('Use legacy client token').uncheck();
  await page.getByLabel('Connection label').fill('Password grant');
  await page.getByLabel('Client ID', { exact: true }).fill('reader');
  await page.getByLabel('Password', { exact: true }).fill('incorrect-password');
  await page.getByRole('button', { name: 'Connect', exact: true }).click();
  await expect(page.getByRole('alert')).toHaveText('Login failed. Check client ID and password.');
  await page.getByLabel('Password', { exact: true }).fill(password);
  await page.getByRole('button', { name: 'Connect', exact: true }).click();
  await expect(page.getByText('Server connected')).toBeVisible();
  const session = await page.evaluate(() => {
    const grants = JSON.parse(sessionStorage.getItem('media-hub-browser-grants') || '[]');
    return grants.find((grant: { label: string }) => grant.label === 'Password grant')?.token as string;
  });
  expect(session).toMatch(/^[0-9a-f]{64}$/);
  expect(session).not.toBe(originalToken);
  expect(await page.evaluate(secret => JSON.stringify(sessionStorage).includes(secret), password)).toBe(false);
  await page.reload();
  await expect(page.getByText('Server connected')).toBeVisible();
  await page.getByRole('link', { name: 'Settings', exact: true }).click();
  await expect(page.getByRole('button', { name: '+ Add Portal', exact: true })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Reset password', exact: true })).toHaveCount(0);
  expect((await request.put('/api/v1/password', { headers: { Authorization: 'Bearer ' + session }, data: { password: 'unauthorized-reset' } })).status()).toBe(403);
  expect((await request.post('/api/v1/portals', { headers: { Authorization: 'Bearer ' + session }, data: { label: 'Bad', url: 'https://bad.example', mac: '02:00:00:00:00:33' } })).status()).toBe(403);
  expect((await request.put('/api/v1/password', { headers: { Authorization: 'Bearer ' + originalToken }, data: { password: 'replacement-fixture-password' } })).status()).toBe(200);
  expect((await request.get('/api/v1/portals', { headers: { Authorization: 'Bearer ' + session } })).status()).toBe(401);
  expect((await request.get('/api/v1/portals', { headers: { Authorization: 'Bearer ' + originalToken } })).status()).toBe(200);
});

test('adds, edits and deletes server-backed portals without exposing secrets to the browser', async ({ page }) => {
  await signIn(page, token);
  await page.getByRole('link', { name: 'Settings', exact: true }).click();
  await expect(page.locator('.portal-list .panel.portal')).toHaveCount(1);
  await page.getByRole('button', { name: '+ Add Portal', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'Add portal', exact: true });
  await dialog.getByLabel('Name', { exact: true }).fill('Second portal');
  await dialog.getByLabel('Portal URL', { exact: true }).fill('https://second.example/stalker_portal');
  await dialog.getByLabel('MAC address', { exact: true }).fill('02:00:00:00:00:44');
  await dialog.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(dialog).toHaveCount(0);
  const card = page.locator('.portal-list .panel.portal').filter({ hasText: 'Second portal' });
  await expect(card).toBeVisible();
  await card.getByRole('button', { name: 'Edit Second portal', exact: true }).click();
  const editDialog = page.getByRole('dialog', { name: 'Edit portal', exact: true });
  await editDialog.getByLabel('Name', { exact: true }).fill('Second portal edited');
  await editDialog.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(editDialog).toHaveCount(0);
  await page.reload();
  await page.getByRole('link', { name: 'Settings', exact: true }).click();
  const editedCard = page.locator('.portal-list .panel.portal').filter({ hasText: 'Second portal edited' });
  await expect(editedCard).toBeVisible();
  await editedCard.getByRole('button', { name: 'Edit Second portal edited', exact: true }).click();
  const settingsDialog = page.getByRole('dialog', { name: 'Edit portal', exact: true });
  await settingsDialog.getByRole('button', { name: 'Delete portal', exact: true }).click();
  await expect(page.getByRole('dialog', { name: 'Delete portal?', exact: true })).toBeVisible();
  const deletionResponse = page.waitForResponse(response => response.request().method() === 'DELETE' && /\/api\/v1\/portals\//.test(response.url()));
  await page.getByRole('dialog', { name: 'Delete portal?', exact: true }).getByRole('button', { name: 'Delete portal', exact: true }).click();
  await expect(deletionResponse).resolves.toBeTruthy();
  await expect(page.locator('.portal-list .panel.portal')).toHaveCount(1);
});


test('arrow browsing coalesces sidebar history and leaves explicit actions untouched', async ({ page }) => {
  await signIn(page);
  await expect(page.getByText('Server connected')).toBeVisible();
  const nav = page.getByRole('navigation', { name: 'Main navigation' });
  const home = nav.getByRole('link', { name: 'Home', exact: true });
  const live = nav.getByRole('link', { name: 'Live TV', exact: true });
  const catchup = nav.getByRole('link', { name: 'Catch-up', exact: true });
  const movies = nav.getByRole('link', { name: 'Movies', exact: true });
  const before = await page.evaluate(() => history.length);
  await home.focus();
  await page.keyboard.press('ArrowDown');
  await expect(live).toBeFocused();
  await expect(live).toHaveAttribute('aria-current', 'page');
  await expect(page.locator('video')).toHaveCount(0);
  await page.keyboard.press('ArrowDown');
  await expect(catchup).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(movies).toBeFocused();
  await expect(movies).toHaveAttribute('aria-current', 'page');
  expect(await page.evaluate(() => history.length)).toBe(before + 1);
  await page.goBack();
  await expect(home).toBeFocused();
  await expect(home).toHaveAttribute('aria-current', 'page');
  await page.goForward();
  await expect(movies).toHaveAttribute('aria-current', 'page');
  await expect(page.locator('video')).toHaveCount(0);
});
