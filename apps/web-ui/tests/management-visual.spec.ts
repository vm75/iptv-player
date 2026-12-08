import { expect, test } from '@playwright/test';

const views = [
  ['12', 'Profile Management'],
  ['13', ''],
  ['14', 'Portal Management'],
  ['20', 'YouTube'],
  ['local-library', 'Local Library'],
];

for (const [reference, section] of views) {
  test(`current management layout matches the frozen mockup: ${section || 'Settings'}`, async ({ page }) => {
    await page.goto('/#settings' + (section ? '/' + encodeURIComponent(section) : ''));
    await expect(page.getByRole('heading', { name: section || 'Settings', exact: true }).last()).toBeVisible();
    await expect(page).toHaveScreenshot(reference + '.png', { maxDiffPixelRatio: .005 });
  });
}
