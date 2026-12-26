import assert from 'node:assert/strict';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';

const output = '../.work/website';
const host = 'https://prism.logitropic.com';
const read = (file) => readFileSync(join(output, file), 'utf8');
const files = readdirSync(output, { recursive: true }).filter((f) => f.endsWith('.html'));
const pages = new Map(
  files.map((file) => [file === 'index.html' ? '/' : '/' + file.slice(0, -5), read(file)]),
);
const sitemap = read('sitemap-0.xml');

test('the homepage and guides share one stable release and the same verified downloads', () => {
  const home = pages.get('/');
  const install = pages.get('/docs/getting-started/installation');
  const releases = 'https://github.com/hieunguyen1053/prism/releases';
  const version = home.match(/\/releases\/tag\/v(\d+\.\d+\.\d+)"/)?.[1];
  assert.ok(version, 'the release badge links to a stable version');
  for (const page of [home, install, pages.get('/docs')]) {
    assert.ok(page.includes(`href="${releases}/tag/v${version}"`));
    assert.ok(page.includes(`Prism ${version}`));
  }
  const files = [
    `Prism-${version}-macOS-arm64.dmg`,
    `Prism-${version}-Windows-x64-Setup.exe`,
    `Prism-${version}-Ubuntu-24.04-amd64.deb`,
    'SHA256SUMS.txt',
  ];
  for (const html of [home, install]) {
    const downloads = [...html.matchAll(/href="([^"]+\/releases\/download\/[^"]+)"/g)];
    assert.deepEqual(
      downloads.map((match) => match[1]).sort(),
      files.map((file) => `${releases}/download/v${version}/${file}`).sort(),
    );
  }
  for (const [path, html] of pages)
    assert.doesNotMatch(html, /releases\/(?:download|tag)\/1\.0\.0-alpha\.1/, path);
});

test('users can find the security policy and report vulnerabilities privately', () => {
  const security = 'https://github.com/hieunguyen1053/prism/security';
  assert.ok(pages.get('/').includes(`href="${security}/policy"`));
  for (const path of ['/docs/development/contributing', '/docs/reference/troubleshooting']) {
    assert.ok(pages.get(path).includes(`href="${security}/advisories/new"`), path);
  }
});

test('internal paths, fragments and images resolve in static output', () => {
  for (const [path, html] of pages) {
    assert.match(html, /<h1[ >]/, path);
    assert.ok(html.includes('rel="canonical" href="' + host + path + '"'), path);
    if (path !== '/404') assert.ok(sitemap.includes('<loc>' + host + path + '</loc>'), path);
    for (const [, ref] of html.matchAll(/(?:href|src)="([^"]+)"/g)) {
      const url = new URL(ref, host + path);
      if (url.origin !== host) continue;
      const target = pages.get(url.pathname);
      assert.ok(target || existsSync(join(output, url.pathname)), path + ' links to ' + ref);
      if (url.hash)
        assert.ok(
          target?.includes('id="' + decodeURIComponent(url.hash.slice(1)) + '"'),
          path + ' links to missing ' + ref,
        );
    }
  }
  assert.ok(!sitemap.includes(host + '/404'));
});

test('each public Markdown guide has a page, edit link, sidebar link and search entry', () => {
  const overview = pages.get('/docs');
  assert.ok(overview);
  const sources = readdirSync('../docs', { recursive: true }).filter((f) => f.endsWith('.md'));
  let total = 0;
  for (const file of sources) {
    const source = readFileSync(join('../docs', file), 'utf8');
    const route = file === 'index.md' ? '/docs' : '/docs/' + file.slice(0, -3);
    if (/^status: draft$/m.test(source)) {
      assert.ok(!pages.has(route) && !sitemap.includes(host + route + '</loc>'), file);
      continue;
    }
    total++;
    const page = pages.get(route);
    assert.ok(page?.includes('data-pagefind-body'), route);
    const editPath =
      process.env.DOCS_FEEDBACK_ONLY === 'true'
        ? '/issues/new?title=Docs%20feedback'
        : '/edit/main/docs/' + file;
    assert.ok(page.includes(editPath), route);
    assert.ok(overview.includes('href="' + route + '"'), route);
    assert.equal(
      page.includes('class="availability"'),
      /^status: unreleased$/m.test(source),
      route,
    );
  }
  assert.equal(JSON.parse(read('pagefind/pagefind-entry.json')).languages.en.page_count, total);
});
