import { test, expect } from '@playwright/test';

test('choose a screenshot, open installation and copy a command', async ({ page, context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await page.goto('/');
  await page.getByRole('button', { name: 'Git changes' }).click();
  await expect(page.getByAltText(/Git panel/)).toBeVisible();
  await page.getByRole('link', { name: 'Download Prism', exact: true }).click();
  await expect(page).toHaveURL(/\/#download$/);
  const downloads = page.locator('#download');
  await expect(downloads.getByRole('link', { name: /^Download Prism for / })).toHaveCount(3);
  await downloads.getByRole('link', { name: 'Installation guide' }).click();
  await expect(page).toHaveURL(/\/docs\/getting-started\/installation$/);
  await page.locator('.codebox').filter({ hasText: 'apt install' }).getByRole('button').click();
  await expect
    .poll(() => page.evaluate(() => navigator.clipboard.readText()))
    .toContain('apt install');
});

test('download help links to verification and the relevant first-run prompts', async ({ page }) => {
  const help = page.locator('#download');
  for (const [link, section, instruction] of [
    ['Verify your download', 'verify-the-download', 'SHA256SUMS.txt'],
    ['macOS Gatekeeper', 'macos', 'Open Anyway'],
    ['Windows SmartScreen', 'windows', 'Run anyway'],
  ]) {
    await page.goto('/#download');
    await help.getByRole('link', { name: link }).click();
    await expect(page).toHaveURL('/docs/getting-started/installation#' + section);
    await expect(page.locator('article h2#' + section)).toBeInViewport();
    const article = page.getByRole('article');
    await expect(article.getByText(instruction, { exact: true }).first()).toBeVisible();
  }
});

test('search the production index from the keyboard', async ({ page }) => {
  await page.goto('/docs');
  await page.keyboard.press('Control+k');
  const field = page.getByRole('searchbox');
  await field.fill('Zotero');
  await expect(page.locator('.matches a').first()).toHaveAttribute('href', '/docs/research/zotero');
  await field.press('ArrowDown');
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(/\/docs\/research\/zotero$/);
  await page.locator('#open-search').click();
  await field.fill('zzzzxyzqqqprismunknown');
  await expect(page.getByText('No results.', { exact: false })).toBeVisible();
  await field.press('Escape');
  await expect(page.getByRole('dialog')).toBeHidden();
});

test('mobile navigation and theme persist across pages', async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 850 });
  await page.emulateMedia({ colorScheme: 'light' });
  await page.goto('/docs');
  await page.locator('#theme').click();
  await page.locator('.browse').click();
  await page.locator('summary', { hasText: 'Editor' }).click();
  await page.locator('#topics').getByText('Keyboard shortcuts', { exact: true }).click();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await page.locator('#menubtn').click();
  await page.locator('#mainnav').getByText('Features').click();
  await expect(page).toHaveURL(/\/#features$/);
  expect((await page.goto('/docs/missing-page'))?.status()).toBe(404);
});

test('no horizontal page overflow on desktop or mobile', async ({ page }) => {
  for (const width of [375, 768, 1440, 1920]) {
    await page.setViewportSize({ width, height: 900 });
    for (const route of [
      '/',
      '/docs',
      '/docs/getting-started/installation',
      '/docs/development/build-from-source',
      '/docs/development/testing',
    ]) {
      await page.goto(route);
      await page.evaluate(() => document.fonts.ready);
      expect(
        await page.evaluate(() => document.documentElement.scrollWidth),
        route,
      ).toBeLessThanOrEqual(width);
    }
  }
});
