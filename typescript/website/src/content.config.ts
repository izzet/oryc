import { defineCollection } from 'astro:content';
import { glob } from 'astro/loaders';
import { guides } from './guides';

// The guides live in the repository's docs folder, so there is one copy to maintain.
export const collections = {
  docs: defineCollection({
    loader: glob({
      base: '../../docs',
      pattern: [...guides.map((guide) => `${guide.file}.md`), 'privacy.md'],
      generateId: ({ entry }) => entry.replace(/\.md$/, ''),
    }),
  }),
};
