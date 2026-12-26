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
