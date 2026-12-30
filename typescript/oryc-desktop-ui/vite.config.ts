import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { cpSync, mkdirSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const pdfRoot = dirname(require.resolve('pdfjs-dist/package.json'));
export default defineConfig({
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
  build: { target: ['es2020', 'safari15'] },
  worker: { format: 'es' },
});
