import js from '@eslint/js';
import { defineConfig, globalIgnores } from 'eslint/config';
import svelte from 'eslint-plugin-svelte';
import ts from 'typescript-eslint';
import globals from 'globals';
import svelteConfig from './typescript/oryc-desktop-ui/svelte.config.js';

export default defineConfig([
  globalIgnores([
    '**/node_modules/**',
    '**/target/**',
    '**/dist/**',
    '**/public/pdfjs/**',
    '**/gen/**',
    '**/.astro/**',
    '.verification/**',
    'tools/ssh-verify/**',
    'tools/viewer-verify/**',
  ]),
  js.configs.recommended,
  ts.configs.recommended,
  svelte.configs.recommended,
  {
    files: ['tools/**/*.mjs', '**/*.config.{js,mjs,ts}'],
    languageOptions: { globals: globals.node },
  },
  {
    files: ['typescript/oryc-desktop-ui/src/**/*.{ts,svelte}'],
    languageOptions: { globals: globals.browser },
  },
  {
    files: ['**/*.svelte'],
    languageOptions: {
      parserOptions: {
        parser: ts.parser,
        extraFileExtensions: ['.svelte'],
        svelteConfig,
      },
    },
  },
]);
