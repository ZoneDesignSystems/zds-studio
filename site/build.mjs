// Puts the presentation page, the web version of the app and the guide together in site/dist.
//   node site/build.mjs        after npm run build:web in app
//
// The Windows setup comes from the release v<version> of the GitHub repository. Without a
// repository, a copy of the setup made here is used, so that the page can be tried.
import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const site = dirname(fileURLToPath(import.meta.url)), root = join(site, '..'), out = join(site, 'dist');
const version = readFileSync(join(root, 'Cargo.toml'), 'utf8').match(/^version = "(.+)"/m)[1];
let repository = process.env.GITHUB_REPOSITORY;
if (!repository) try { repository = execFileSync('git', ['remote', 'get-url', 'origin'], { cwd: root, stdio: ['ignore', 'pipe', 'ignore'] }).toString().match(/github\.com[:/](.+?)(\.git)?\s*$/)?.[1]; } catch { /* none yet */ }

rmSync(out, { recursive: true, force: true });
mkdirSync(join(out, 'pictures'), { recursive: true });
for (const name of ['data.json', 'overpass.woff2', 'overpass-LICENSE.txt']) cpSync(join(site, name), join(out, name));
cpSync(join(site, 'pictures'), join(out, 'pictures'), { recursive: true });
cpSync(join(root, 'app/src/lib/logo.svg'), join(out, 'logo.svg'));
cpSync(join(root, 'app/dist-web'), join(out, 'app'), { recursive: true });
for (const name of ['moves-inside', 'borders', 'migration', 'assistant']) cpSync(join(out, `app/guide/${name}.webp`), join(out, `pictures/${name}.webp`));

const setup = `ZDS Studio_${version}_x64-setup.exe`, here = join(root, 'target/release/bundle/nsis', setup);
let download = `https://github.com/${repository}/releases/download/v${version}/${setup.replaceAll(' ', '.')}`;
if (!repository) {
  if (!existsSync(here)) throw new Error('No GitHub repository, and no setup file made here');
  mkdirSync(join(out, 'download'));
  cpSync(here, join(out, 'download', setup));
  download = `download/${encodeURIComponent(setup)}`;
}
const { width, height } = JSON.parse(readFileSync(join(site, 'data.json'), 'utf8')).uk.size;
const values = { download, version, size: Math.round(existsSync(here) ? statSync(here).size / 1e6 : 33), tall: (height / width).toFixed(4),
  source: repository ? `<a href="https://github.com/${repository}">Source code</a>` : '' };
const page = readFileSync(join(site, 'index.html'), 'utf8').replace(/<!--(\w+)-->/g, (_, name) => { if (!(name in values)) throw new Error(`nothing for ${name}`); return values[name]; });
writeFileSync(join(out, 'index.html'), page);
console.log(`site/dist: ${readdirSync(out).join(', ')}; Windows setup from ${download}`);
