import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { cpSync, mkdirSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
const require = createRequire(import.meta.url);
const pdfRoot = dirname(require.resolve('pdfjs-dist/package.json'));
// Tauri names the platform it builds for; a plain `vite` run builds for this one.
const mac = ['darwin', 'macos'].includes(
  process.env.TAURI_ENV_PLATFORM ?? process.platform,
);
const macPdfEngine = fileURLToPath(
  new URL('src/lib/pdf/pdf-engine.mac.ts', import.meta.url),
);
export default defineConfig({
  resolve: {
    alias: mac ? [{ find: /^\.\/pdf-engine$/, replacement: macPdfEngine }] : [],
  },
  plugins: [
    svelte(),
    {
      name: 'local-pdf-assets',
      buildStart() {
        for (const folder of ['cmaps', 'standard_fonts', 'wasm', 'iccs']) {
          mkdirSync(resolve('public/pdfjs', folder), { recursive: true });
          cpSync(resolve(pdfRoot, folder), resolve('public/pdfjs', folder), {
            recursive: true,
          });
        }
      },
    },
  ],
  clearScreen: false,
  server: { host: '127.0.0.1' },
  // macOS 12 ships Safari 15.
  build: { target: mac ? 'safari15' : 'es2022' },
  worker: { format: 'es' },
});
