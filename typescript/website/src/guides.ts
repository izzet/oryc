export const repository = 'https://github.com/izzet/oryc';
export const store = 'https://apps.microsoft.com/detail/9P8J3G1J5K0W';

export const guides = [
  { file: 'usage', slug: 'usage', title: 'Using Oryc' },
  { file: 'agents', slug: 'agents', title: 'Coding agents' },
  { file: 'ssh-support-matrix', slug: 'ssh', title: 'SSH support' },
  { file: 'security', slug: 'security', title: 'Security' },
];

/** Prefix a site path with the configured Astro base URL. */
export function path(target = ''): string {
  return `${import.meta.env.BASE_URL.replace(/\/$/, '')}/${target}`;
}

/** Point relative Markdown links at the site, or at GitHub for other files. */
export function resolveLinks(html: string): string {
  return html.replace(
    /href="(?!https?:|#|mailto:)([^"#]+)(#[^"]*)?"/g,
    (_, target: string, hash = '') => {
      const file = new URL(target, 'https://repo/docs/').pathname.slice(1);
      const guide = guides.find((item) => `docs/${item.file}.md` === file);
      return guide
        ? `href="${path(`docs/${guide.slug}/`)}${hash}"`
        : `href="${repository}/blob/main/${file}${hash}"`;
    },
  );
}
