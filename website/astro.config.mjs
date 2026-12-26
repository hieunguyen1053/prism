import { defineConfig } from 'astro/config';
import sitemap from '@astrojs/sitemap';

export default defineConfig({
  site: 'https://prism.logitropic.com',
  outDir: '../.work/website',
  cacheDir: '../.work/astro-cache',
  trailingSlash: 'never',
  build: { format: 'file' },
  integrations: [sitemap({ filter: (url) => !url.endsWith('/404') })],
  markdown: { shikiConfig: { themes: { light: 'github-light', dark: 'github-dark' } } },
  vite: {
    server: { fs: { allow: ['.', '../docs', '../assets/palette.json', '../.work/astro-cache'] } },
  },
});
