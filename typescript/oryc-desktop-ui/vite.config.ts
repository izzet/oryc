import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import istanbul from 'vite-plugin-istanbul';
import { cpSync, mkdirSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const pdfRoot = dirname(require.resolve('pdfjs-dist/package.json'));
// Set by CI for the build the GUI tests run, never for a release.
const coverage = process.env.ORYC_UI_COVERAGE === '1';
export default defineConfig({
  plugins: [
    svelte(),
    coverage &&
      istanbul({
        include: 'src/**/*',
        // The test scenarios themselves.
        exclude: ['src/lib/verification.ts'],
        extension: ['.ts', '.svelte'],
        forceBuildInstrument: true,
      }),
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
  // Syntax can't be chosen at run time. macOS 12 ships Safari 15, and Tauri names
  // the platform it builds for.
  build: {
    target: process.env.TAURI_ENV_PLATFORM === 'darwin' ? 'safari15' : 'es2022',
  },
  worker: { format: 'es' },
});
