import { defineConfig } from 'astro/config';

export default defineConfig({
  site: 'https://oryc.app',
  trailingSlash: 'always',
  devToolbar: { enabled: false },
  markdown: { shikiConfig: { theme: 'vitesse-dark' } },
});
