import type { Challenge, DocumentInfo } from '../../lib/types';

export interface Presentation {
  label: string;
  tone: 'normal' | 'busy' | 'warning' | 'error';
  detail: string;
  transient?: boolean;
}

export function documentStatus(
  doc: DocumentInfo,
  challenges: Challenge[],
  rendering: boolean,
  renderError: string,
): Presentation {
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
      label: 'PDF unavailable',
      tone: 'error',
      detail: doc.detail,
    };
  if (rendering)
    return {
      label: 'Updating preview…',
      tone: 'busy',
      detail: 'Preparing the PDF preview.',
      transient: true,
    };
  if (doc.status === 'invalid' || renderError)
    return {
      label: doc.confirmed ? 'Waiting for valid PDF…' : 'Could not display PDF',
      tone: doc.confirmed ? 'warning' : 'error',
      detail: renderError || doc.detail,
    };
  if (doc.status === 'waiting')
    return {
      label: 'Waiting for PDF…',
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
        label: 'Reading PDF…',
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
        detail: 'Watching for changes to this PDF.',
      };
  }
}
