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
    ['in-app updates', 'update-from-prism', 'Update and restart'],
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

test('guide selection, text and keyboard focus stay legible in both themes', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'light' });
  await page.goto('/docs/development/design-system');
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Design system');
  const selected = page.locator('.sidebar nav a[aria-current]');
  await expect(selected).toHaveText('Design system');
  const screenshot = page.locator('article img[src="/open-file-dark.webp"]');
  await screenshot.scrollIntoViewIfNeeded();
  await expect
    .poll(() => screenshot.evaluate((img: HTMLImageElement) => img.naturalWidth))
    .toBeGreaterThan(0);
  for (const mode of ['light', 'dark']) {
    if (mode === 'dark') await page.locator('#theme').click();
    await page.keyboard.press('Tab');
    await selected.focus();
    await expect(selected).toBeFocused();
    const ratios = await selected.evaluate(async (element) => {
      await Promise.all(element.getAnimations().map((animation) => animation.finished));
      function luminance(color: string) {
        const values = color.match(/[\d.]+/g)?.map(Number);
        if (!values || values.length !== 3) throw new Error('Expected opaque RGB, got ' + color);
        const [red, green, blue] = values.map((channel) => {
          const v = channel / 255;
          return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
        });
        return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
      }
      function contrast(a: string, b: string) {
        const x = luminance(a);
        const y = luminance(b);
        return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
      }
      const style = getComputedStyle(element);
      const body = getComputedStyle(document.body);
      return {
        mode: getComputedStyle(document.documentElement).colorScheme,
        body: contrast(body.color, body.backgroundColor),
        selected: contrast(style.color, style.backgroundColor),
        focus:
          style.outlineStyle === 'none' ? 0 : contrast(style.outlineColor, body.backgroundColor),
      };
    });
    expect(ratios.mode).toBe(mode);
    expect(ratios.body).toBeGreaterThanOrEqual(4.5);
    expect(ratios.selected).toBeGreaterThanOrEqual(4.5);
    expect(ratios.focus).toBeGreaterThanOrEqual(3);
  }
});

test('no horizontal page overflow on desktop or mobile', async ({ page }) => {
  for (const width of [375, 768, 1440, 1920]) {
    await page.setViewportSize({ width, height: 900 });
    for (const route of [
      '/',
      '/docs',
      '/docs/getting-started/installation',
      '/docs/editor/search',
      '/docs/assistant/attachments',
      '/docs/development/build-from-source',
      '/docs/development/design-system',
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

test('color samples keep a readable value beside each swatch on mobile', async ({ page }) => {
  await page.goto('/docs/development/design-system');
  const table = page.locator('article table').first();
  const samples = table.locator('code.color-value');
  await expect(samples.first()).toBeVisible();
  await expect(samples).toHaveCount(32);
  await page.evaluate(() => document.fonts.ready);
  for (const width of [375, 320]) {
    await page.setViewportSize({ width, height: 820 });
    expect(await table.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
    const wrapped = await table.locator('td code').evaluateAll((codes) =>
      codes.filter((el) => el.getClientRects().length > 1).map((el) => el.textContent),
    );
    expect(wrapped).toEqual([]);
  }
  const intact = await samples.evaluateAll((codes) =>
    codes.every((el) => {
      const style = getComputedStyle(el);
      const swatch = getComputedStyle(el, '::before');
      return (
        style.whiteSpace === 'nowrap' &&
        swatch.backgroundColor !== 'rgba(0, 0, 0, 0)' &&
        style.getPropertyValue('--sample').trim() === el.textContent
      );
    }),
  );
  expect(intact).toBe(true);
});
