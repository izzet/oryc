import { defineConfig } from 'astro/config';

export default defineConfig({
  site: 'https://izzet.github.io',
  base: '/oryc',
  trailingSlash: 'always',
  devToolbar: { enabled: false },
  markdown: { shikiConfig: { theme: 'vitesse-dark' } },
});
