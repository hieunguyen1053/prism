export const repo = 'https://github.com/hieunguyen1053/prism';
export const sponsor = 'https://github.com/sponsors/hieunguyen1053';
export const releaseVersion = '1.0.0';
export const release = repo + '/releases/tag/v' + releaseVersion;
const download = repo + '/releases/download/v' + releaseVersion + '/';
export const installer = (platform: string) => download + 'Prism-' + releaseVersion + '-' + platform;
export const checksums = download + 'SHA256SUMS.txt';
export const start = '/docs/getting-started/installation';
export const build = '/docs/development/build-from-source';
