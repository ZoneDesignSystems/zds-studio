import { svelte } from '@sveltejs/vite-plugin-svelte';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';

// `vite` and `vite build` make the window of the desktop app, and with
// `--mode web` the version for browsers.
export default defineConfig(({ mode }) => {
  const web = mode === 'web';
  // The page may only talk to its own server, to the one with street maps, and
  // for the assistant to OpenRouter and the data services (see web/outside.ts),
  // so files that people open cannot leave their computer.
  const policy = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self' https://tiles.openfreemap.org https://openrouter.ai https://www.nomisweb.co.uk https://services1.arcgis.com; img-src 'self' data: blob: https://tiles.openfreemap.org; style-src 'self' 'unsafe-inline'; worker-src 'self' blob:";
  return {
    plugins: [
      svelte(),
      web && {
        name: 'policy',
        apply: 'build' as const,
        transformIndexHtml: () => [{ tag: 'meta', attrs: { 'http-equiv': 'Content-Security-Policy', content: policy }, injectTo: 'head-prepend' as const }],
      },
    ],
    // Works under any address, such as name.github.io/repository/.
    base: web ? './' : '/',
    publicDir: web ? 'web-files' : false,
    resolve: { alias: { $platform: fileURLToPath(new URL(`./src/platform/${web ? 'web' : 'desktop'}.ts`, import.meta.url)) } },
    clearScreen: false,
    // The page's own server does what isolate.js does elsewhere.
    server: { headers: web ? { 'Cross-Origin-Opener-Policy': 'same-origin', 'Cross-Origin-Embedder-Policy': 'require-corp' } : {}, port: web ? 1421 : 1420, strictPort: true, watch: { ignored: ['**/src-tauri/**'] } },
    // As on GitHub Pages, so that isolate.js is tried too.
    preview: { headers: {} },
    worker: { format: 'es' as const },
    build: { target: 'es2022', chunkSizeWarningLimit: 2000, outDir: web ? 'dist-web' : 'dist', rolldownOptions: { output: { assetFileNames: (asset: { names: string[] }) => (asset.names[0] === 'isolate.js' ? 'isolate.js' : 'assets/[name]-[hash][extname]') } } },
  };
});
