import type { Challenge, DocumentFormat, DocumentInfo } from '../../lib/types';

export interface Presentation {
  label: string;
  /** Heads the details, where it differs from the label. */
  title?: string;
  tone: 'normal' | 'busy' | 'warning' | 'error';
  detail: string;
  transient?: boolean;
}

function fileKind(format: DocumentFormat) {
  if (format === 'pdf') return 'PDF';
  if (format === 'mermaid') return 'diagram';
  return format === 'markdown' ? 'Markdown file' : 'image';
}

export function documentStatus(
  doc: DocumentInfo,
  challenges: Challenge[],
  rendering: boolean,
  renderError: string,
  errorLine: number,
): Presentation {
  const kind = fileKind(doc.format);
  const challenge = challenges.find((challenge) => challenge.owner === doc.id);
  if (challenge)
    return {
      label:
        challenge.kind === 'trust' ? 'Verify host key' : 'Sign-in required',
      tone: 'error',
      detail: challenge.title,
    };
  if (doc.status === 'disconnected')
    return {
      label: 'Connection failed',
      tone: 'error',
      detail: doc.detail,
    };
  if (doc.status === 'reconnecting')
    return {
      label: 'Reconnecting…',
      tone: 'warning',
      detail: doc.detail,
    };
  if (doc.status === 'unavailable')
    return {
      label: `${kind[0].toUpperCase()}${kind.slice(1)} unavailable`,
      tone: 'error',
      detail: doc.detail,
    };
  if (rendering)
    return {
      label: 'Updating preview…',
      tone: 'busy',
      detail: `Preparing the ${kind} preview.`,
      transient: true,
    };
  if (doc.status === 'invalid' || renderError) {
    const title = doc.confirmed
      ? `Waiting for valid ${kind}…`
      : `Could not display ${kind}`;
    return {
      label: renderError && errorLine ? `Error on line ${errorLine}` : title,
      title,
      tone: doc.confirmed ? 'warning' : 'error',
      detail: renderError || doc.detail,
    };
  }
  if (doc.status === 'waiting')
    return {
      label: `Waiting for ${kind}…`,
      tone: 'warning',
      detail: doc.detail,
    };
  switch (doc.status) {
    case 'opening':
      return { label: 'Opening…', tone: 'busy', detail: doc.detail };
    case 'connecting':
      return { label: 'Connecting…', tone: 'busy', detail: doc.detail };
    case 'downloading':
      return {
        label: 'Downloading…',
        tone: 'busy',
        detail: doc.detail,
        transient: true,
      };
    case 'reading':
      return {
        label: `Reading ${kind}…`,
        tone: 'busy',
        detail: doc.detail,
        transient: true,
      };
    case 'ready':
      return {
        label: 'Updating preview…',
        tone: 'busy',
        detail: doc.detail,
        transient: true,
      };
    default:
      return {
        label: 'Watching',
        tone: 'normal',
        detail: `Watching for changes to this ${kind}.`,
      };
  }
}
