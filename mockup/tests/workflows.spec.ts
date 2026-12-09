import { expect, test } from '@playwright/test';

test('Home fits three independent shelves at reference size', async ({ page }) => {
  await page.goto('/');
  for (const label of ['Recently Opened Channels', 'Continue Watching', 'Watch Next']) {
    const shelf = page.getByRole('region', { name: label });
    await expect(shelf).toBeInViewport({ ratio: .99 });
    const rail = shelf.locator('.rail');
    expect(await rail.evaluate(element => element.scrollWidth > element.clientWidth)).toBe(true);
    const others = page.locator('.rail');
    const before = await others.evaluateAll(rails => rails.map(element => element.scrollLeft));
    await shelf.getByRole('button', { name: 'More ' + label }).click();
    await expect.poll(() => rail.evaluate(element => element.scrollLeft)).toBeGreaterThan(0);
    const after = await others.evaluateAll(rails => rails.map(element => element.scrollLeft));
    expect(after.filter((value, index) => before[index] === 0 && value > 0)).toHaveLength(1);
  }
});

test('browse, hide categories, search, favorite and switch profile', async ({ page }) => {
  await page.goto('/#movies');
  await page.getByRole('searchbox', { name: 'Filter movies' }).fill('dune');
  await expect(page.getByRole('button', { name: 'Dune: Part Two 2024' })).toBeVisible();
  await page.getByRole('button', { name: 'Manage Movies categories' }).click();
  await page.getByRole('checkbox', { name: /Sci-Fi/ }).uncheck();
  await page.getByRole('button', { name: 'Apply changes' }).click();
  await expect(page.getByRole('button', { name: 'Dune: Part Two 2024' })).toHaveCount(0);
  await page.getByRole('link', { name: 'Search' }).click();
  await page.getByRole('searchbox').fill('inception');
  await page.getByRole('button', { name: 'Remove Inception from favorites' }).click();
  await page.getByRole('link', { name: 'Favorites' }).click();
  await expect(page.getByRole('button', { name: /Inception/ })).toHaveCount(0);
  await page.getByRole('button', { name: /Personal/ }).click();
  await page.getByRole('button', { name: 'Family', exact: true }).click();
  await expect(page.getByText('No matches found')).toBeVisible();
  await page.getByRole('link', { name: 'Movies' }).click();
  await expect(page.getByRole('button', { name: 'Sci-Fi 642', exact: true })).toBeVisible();
  await page.reload();
  await expect(page.getByRole('button', { name: /Family/ })).toBeVisible();
  await page.getByRole('button', { name: /Family/ }).click();
  await page.getByRole('button', { name: 'Manage profiles' }).click();
  await page.getByRole('button', { name: 'Add Profile' }).click();
  await page.getByRole('textbox', { name: 'Name' }).fill('Cinema');
  await page.getByRole('button', { name: 'Save' }).click();
  await page.getByRole('button', { name: /^Cinema/ }).click();
  await expect(page.getByRole('button', { name: /Cinema Active/ })).toBeVisible();
});

test('live guide, replay and media watch progress survive reload', async ({ page }) => {
  const slider = page.getByRole('slider');
  async function seekAndWaitForCheckpoint(key: string, position: number) {
    const duration = Number(await slider.getAttribute('max'));
    await slider.fill(String(position));
    await expect.poll(() => page.evaluate(({ key, duration }) => {
      const state = JSON.parse(localStorage.getItem('iptv-desktop-prototype-v1')!);
      return Math.round(state.profiles[state.active].progress[key] * duration);
    }, { key, duration })).toBe(position);
  }

  await page.goto('/#live/sky');
  await page.getByRole('button', { name: 'Catch-up', exact: true }).click();
  await page.getByRole('button', { name: 'Sun 6' }).click();
  await page.getByRole('button', { name: /Classic Match/ }).click();
  await expect(page.getByText(/CATCH-UP.*Sun 6/)).toBeVisible();
  await page.getByRole('button', { name: 'Pause', exact: true }).click();
  await seekAndWaitForCheckpoint('catch-sky-3-4', 1234);
  await page.reload();
  await expect(slider).toHaveValue('1234');
  await page.getByRole('button', { name: 'Go live', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Live TV', exact: true })).toBeVisible();
  await page.goto('/#series/stranger');
  await page.getByRole('button', { name: 'Resume S3 E2' }).click();
  await page.getByRole('button', { name: 'Pause', exact: true }).click();
  await seekAndWaitForCheckpoint('stranger', 2100);
  await page.keyboard.press('Escape');
  await page.getByRole('link', { name: 'Watch History' }).click();
  await expect(page.getByText(/S3 E2 · 70%/)).toBeVisible();
});

test('browse toolbar sorts both favorite groups and restores focus when closed', async ({ page }) => {
  await page.goto('/#live/sky');
  const toolbar = page.getByRole('group', { name: 'Browse actions' });
  const sort = toolbar.getByRole('button', { name: /^Sort:/ });
  const pin = toolbar.getByRole('checkbox', { name: 'Pin favorites' });
  const dialog = page.getByRole('dialog', { name: 'Sort titles' });
  const channelRows = page.locator('.channel-list .channel-row > button:not(.favorite)');
  await sort.focus();
  await page.keyboard.press('Enter');
  await expect(dialog.getByRole('button', { name: /Last update/ })).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);
  await expect(sort).toBeFocused();

  await sort.click();
  await dialog.getByRole('button', { name: 'Channel number (descending)' }).click();
  await expect(channelRows.nth(0)).toContainText('Sky Sports Main Event HD');
  await expect(channelRows.nth(1)).toContainText('BBC One HD');
  await expect(channelRows.nth(2)).toContainText('Dune Extra');
  await pin.uncheck();
  await expect(channelRows.nth(0)).toContainText('Dune Extra');
  await expect(page.getByRole('button', { name: 'Remove BBC One HD from favorites' })).toBeVisible();

  await page.goto('/#movies');
  await sort.click();
  await expect(dialog.getByRole('button', { name: /Channel number/ })).toHaveCount(0);
  await dialog.getByRole('button', { name: 'Last update (newest first)' }).click();
  const titles = page.locator('.poster-grid .card-link strong');
  await expect(titles.nth(0)).toHaveText('Dune: Part Two');
  await expect(titles.nth(2)).toHaveText('Oppenheimer');
  await pin.uncheck();
  await expect(titles.nth(0)).toHaveText('Oppenheimer');
});

test('download confirmation, queue changes and persistence', async ({ page }) => {
  await page.clock.install();
  await page.goto('/#series/stranger');
  await page.getByRole('button', { name: /Season 2.*9 Episodes/ }).click();
  await page.getByRole('button', { name: 'Download season' }).click();
  await expect(page.getByRole('dialog').getByText('Stranger Things · Season 2')).toBeVisible();
  await page.getByRole('button', { name: 'Start download' }).click();
  await page.getByRole('link', { name: 'Downloads' }).click();
  const row = page.locator('.download-row').filter({ hasText: 'Season 2 · 9 episodes' });
  await expect(row.getByText('Queued')).toBeVisible();
  const movie = page.locator('.download-row').filter({ hasText: 'Dune: Part Two' });
  await movie.getByRole('button', { name: /Pause/ }).click();
  await page.reload();
  await expect(movie.getByText('Paused', { exact: true })).toBeVisible();
  await movie.getByRole('button', { name: /Resume/ }).click();
  await expect(movie.getByText('Downloading')).toBeVisible();
  await page.clock.fastForward(8000);
  await expect(movie.getByText('57% transferred')).toBeVisible();
  await row.getByRole('button', { name: /Cancel/ }).click();
  await expect(row).toHaveCount(0);
});

test('YouTube connection, subscriptions and simulated phone queue', async ({ page }) => {
  await page.goto('/#settings/YouTube');
  await page.getByRole('button', { name: 'Disconnect', exact: true }).click();
  await page.getByRole('button', { name: 'Connect Google', exact: true }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Connect Google' }).click();
  await expect(page.getByText('viewer@example.com')).toBeVisible();
  await page.getByRole('link', { name: 'YouTube' }).click();
  await page.getByRole('button', { name: /Veritasium 3/ }).click();
  await page.getByRole('searchbox', { name: 'Filter videos' }).fill('infinity');
  await expect(page.getByRole('button', { name: /Understanding infinity Veritasium/ })).toBeVisible();
  await page.getByRole('button', { name: 'Link with TV code' }).click();
  await page.getByRole('button', { name: 'Regenerate code' }).click();
  await expect(page.getByText('123 456 789 012')).toHaveCount(0);
  await page.getByRole('button', { name: 'Simulate phone pairing' }).click();
  await page.getByRole('button', { name: 'Play phone queue' }).click();
  await expect(page.getByRole('heading', { name: 'Up next' })).toBeVisible();
  await page.getByRole('button', { name: /An unexpected discovery Veritasium/ }).click();
  await expect(page.getByRole('heading', { name: 'An unexpected discovery' })).toBeVisible();
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Up next' })).toBeVisible();
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await page.getByRole('button', { name: 'Disconnect phone' }).click();
  await expect(page.getByRole('heading', { name: 'Up next' })).toHaveCount(0);
});

test('mobile layouts and TV directional focus', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  for (const route of ['home', 'live', 'movies', 'movies/oppenheimer', 'series', 'series/stranger', 'search/dune', 'favorites', 'history', 'categories', 'profiles', 'settings', 'settings/Portal%20Management', 'settings/Profile%20Management', 'settings/Local%20Library', 'settings/YouTube', 'portals', 'catchup/sky', 'downloads', 'youtube', 'youtube/Veritasium', 'pair', 'video/stranger', 'catch-player/sky/3/5', 'youtube-player/light']) {
    await page.goto('/?mobile=' + encodeURIComponent(route) + '#' + route);
    await expect(page.locator('h1')).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth), route).toBeLessThanOrEqual(390);
  }
  await page.goto('/#home');
  await page.getByRole('button', { name: 'Open navigation' }).click();
  await page.getByRole('link', { name: 'Movies' }).click();
  await expect(page.getByRole('heading', { name: 'Movies' })).toBeVisible();
  await page.setViewportSize({ width: 1920, height: 1080 });
  await page.goto('/?layout=tv#home');
  await expect(page.getByRole('heading', { name: 'Home', exact: true })).toBeVisible();
  await page.keyboard.press('Tab');
  await expect(page.getByRole('button', { name: /Personal/ })).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(page.getByRole('link', { name: 'Home' })).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(page.getByRole('link', { name: 'Live TV' })).toBeFocused();
  expect(await page.locator(':focus-visible').count()).toBe(1);
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { name: 'Live TV', exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Manage Live TV categories' }).click();
  await page.keyboard.press('ArrowDown');
  expect(await page.getByRole('dialog').locator(':focus').count()).toBe(1);
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toHaveCount(0);
});

test('settings consolidate management and persist local library folders', async ({ page }) => {
  await page.goto('/#settings');
  await expect(page.getByRole('navigation', { name: 'Main navigation' }).getByRole('link', { name: 'Portals', exact: true })).toHaveCount(0);
  const settings = page.locator('.settings-nav');
  await expect(settings.getByRole('button')).toHaveText(['Portal Management', 'Profile Management', 'Local Library', 'YouTube']);
  await expect(page.getByRole('heading', { name: 'Portal Management' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Add Portal' })).toBeVisible();
  await settings.getByRole('button', { name: 'Profile Management' }).click();
  await expect(page.getByRole('button', { name: 'Add Profile' })).toBeVisible();
  await settings.getByRole('button', { name: 'Local Library' }).click();
  await page.getByRole('button', { name: 'Add Folder' }).click();
  await page.getByRole('textbox', { name: 'Folder path' }).fill('/media/documentaries');
  await page.getByRole('dialog').getByRole('button', { name: 'Add Folder' }).click();
  const folder = page.locator('.library-folder').filter({ hasText: '/media/documentaries' });
  await expect(folder).toBeVisible();
  await folder.getByRole('button', { name: 'Scan', exact: true }).click();
  await expect(folder.getByText(/Last scanned:/)).toBeVisible();
  await page.reload();
  await expect(folder.getByText(/Last scanned:/)).toBeVisible();
  await folder.getByRole('button', { name: 'Remove /media/documentaries' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Remove folder' }).click();
  await expect(folder).toHaveCount(0);
  await settings.getByRole('button', { name: 'YouTube' }).click();
  await expect(page.getByText('Google account', { exact: true })).toBeVisible();
  await page.goto('/#portals');
  await expect(page.getByRole('heading', { name: 'Portal Management' })).toBeVisible();
});
