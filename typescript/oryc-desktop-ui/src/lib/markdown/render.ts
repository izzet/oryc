import MarkdownIt from 'markdown-it';
import hljs from 'highlight.js/lib/common';
import awk from 'highlight.js/lib/languages/awk';
import cmake from 'highlight.js/lib/languages/cmake';
import dockerfile from 'highlight.js/lib/languages/dockerfile';
import fortran from 'highlight.js/lib/languages/fortran';
import glsl from 'highlight.js/lib/languages/glsl';
import http from 'highlight.js/lib/languages/http';
import julia from 'highlight.js/lib/languages/julia';
import latex from 'highlight.js/lib/languages/latex';
import llvm from 'highlight.js/lib/languages/llvm';
import matlab from 'highlight.js/lib/languages/matlab';
import nginx from 'highlight.js/lib/languages/nginx';
import nix from 'highlight.js/lib/languages/nix';
import powershell from 'highlight.js/lib/languages/powershell';
import properties from 'highlight.js/lib/languages/properties';
import protobuf from 'highlight.js/lib/languages/protobuf';
import tcl from 'highlight.js/lib/languages/tcl';
import type { ImageFormat } from '../image/pixels';
import type { MarkdownOutlineItem } from './find';

hljs.registerLanguage('awk', awk);
hljs.registerLanguage('cmake', cmake);
hljs.registerLanguage('dockerfile', dockerfile);
hljs.registerLanguage('fortran', fortran);
hljs.registerLanguage('glsl', glsl);
hljs.registerLanguage('http', http);
hljs.registerLanguage('julia', julia);
hljs.registerLanguage('latex', latex);
hljs.registerLanguage('llvm', llvm);
hljs.registerLanguage('matlab', matlab);
hljs.registerLanguage('nginx', nginx);
hljs.registerLanguage('nix', nix);
hljs.registerLanguage('powershell', powershell);
hljs.registerLanguage('properties', properties);
hljs.registerLanguage('protobuf', protobuf);
hljs.registerLanguage('tcl', tcl);
hljs.registerAliases(['cuda', 'cu', 'cuh'], { languageName: 'cpp' });
hljs.registerAliases(['slurm', 'sbatch', 'zsh'], { languageName: 'bash' });
hljs.registerAliases(['svelte'], { languageName: 'xml' });
hljs.registerAliases(['jsonc', 'jsonl'], { languageName: 'json' });
hljs.registerAliases(['log', 'text', 'txt'], { languageName: 'plaintext' });

const markdown = new MarkdownIt({
  html: false,
  linkify: true,
  highlight(code, language) {
    if (code.length > 100_000 || !hljs.getLanguage(language)) return '';
    return hljs.highlight(code, { language, ignoreIllegals: true }).value;
  },
});

export function fragmentText(value: string) {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

function slug(value: string) {
  return value
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\p{M}_\-\s]/gu, '')
    .replace(/\s/g, '-');
}

export const headingId = (value: string) =>
  `oryc-md-${slug(fragmentText(value))}`;

export function relativePath(value: string) {
  const path = fragmentText(value.split(/[?#]/, 1)[0]);
  if (
    !path ||
    path.startsWith('/') ||
    path.includes('\0') ||
    /[\\:\r\n]/.test(path)
  )
    return undefined;
  return path;
}

export function imageFormat(path: string): ImageFormat | undefined {
  if (/\.png$/i.test(path)) return 'png';
  if (/\.jpe?g$/i.test(path)) return 'jpeg';
  if (/\.webp$/i.test(path)) return 'webp';
}

markdown.renderer.rules.heading_open = (
  tokens,
  index,
  options,
  env,
  renderer,
) => {
  const title =
    tokens[index + 1].children
      ?.filter((token) => ['text', 'code_inline', 'image'].includes(token.type))
      .map((token) => token.content)
      .join('') ?? '';
  const base = `oryc-md-${slug(title) || 'heading'}`;
  let id = base;
  const headings = env?.headings;
  if (headings instanceof Set) {
    for (let i = 1; headings.has(id); i++) id = `${base}-${i}`;
    headings.add(id);
  }
  tokens[index].attrSet('id', id);
  if (env && Array.isArray(env.outline)) {
    const headingIndex =
      typeof env.headingCount === 'number' ? env.headingCount : 0;
    env.headingCount = headingIndex + 1;
    const trimmed = title.trim();
    if (trimmed) {
      env.outline.push({
        id,
        title: trimmed,
        level: Number(tokens[index].tag.slice(1)) || 1,
        index: headingIndex,
      });
    }
  }
  return renderer.renderToken(tokens, index, options);
};

const renderImage = markdown.renderer.rules.image!;
markdown.renderer.rules.image = (tokens, index, options, env, renderer) => {
  const token = tokens[index];
  const source = token.attrGet('src') ?? '';
  token.attrs = token.attrs?.filter(([name]) => name !== 'src') ?? [];
  token.attrSet('data-oryc-image', source);
  token.attrSet('title', source);
  return renderImage(tokens, index, options, env, renderer);
};

markdown.renderer.rules.link_open = (
  tokens,
  index,
  options,
  _env,
  renderer,
) => {
  const token = tokens[index];
  const href = token.attrGet('href') ?? '';
  token.attrSet('data-oryc-link', href);
  token.attrSet('title', token.attrGet('title') || href);
  token.attrSet('href', '#');
  return renderer.renderToken(tokens, index, options);
};

const renderFence = markdown.renderer.rules.fence!;
markdown.renderer.rules.fence = (tokens, index, options, env, renderer) => {
  const token = tokens[index];
  const language = token.info.trim().split(/\s/, 1)[0].toLowerCase();
  if (language === 'mermaid') {
    return `<pre data-oryc-diagram aria-label="Mermaid source"><code>${markdown.utils.escapeHtml(token.content)}</code></pre>\n`;
  }
  const label = language
    ? `<span class="markdown-code-lang">${markdown.utils.escapeHtml(language)}</span>`
    : '<span class="markdown-code-lang"></span>';
  return `<div class="markdown-code"><div class="markdown-code-bar" data-oryc-ui="code-bar">${label}<div class="markdown-code-actions"><button type="button" data-oryc-select aria-pressed="false" title="Highlight matching occurrences on selection (disables comment popover in this block)">Select</button><button type="button" data-oryc-copy>Copy code</button></div></div>${renderFence(tokens, index, options, env, renderer)}</div>\n`;
};

export function renderMarkdownDocument(source: string): {
  html: string;
  headings: MarkdownOutlineItem[];
} {
  const outline: MarkdownOutlineItem[] = [];
  const html = markdown.render(source, {
    headings: new Set<string>(),
    outline,
    headingCount: 0,
  });
  return { html, headings: outline };
}

export function renderMarkdown(source: string) {
  return renderMarkdownDocument(source).html;
}
