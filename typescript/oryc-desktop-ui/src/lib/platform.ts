const isMac =
  typeof navigator !== 'undefined' &&
  /(Mac|iPhone|iPad|iPod)/i.test(navigator.platform || navigator.userAgent);

// The app sets this where WebKit composites on the CPU. JavaScript cannot tell:
// CSS filters work there, only slowly.
export const softwareCompositing =
  typeof window !== 'undefined' && '__ORYC_SOFTWARE_COMPOSITING__' in window;

export function modShortcut(key: string): string {
  if (isMac) {
    return key === 'Enter' ? '⌘↵' : `⌘${key}`;
  }
  return `Ctrl+${key}`;
}

export function modBadge(key: string): string {
  return isMac ? `⌘${key}` : `Ctrl ${key}`;
}

export function modShiftShortcut(key: string): string {
  return isMac ? `⇧⌘${key}` : `Ctrl+Shift+${key}`;
}

export function modShiftBadge(key: string): string {
  return isMac ? `⇧⌘${key}` : `Ctrl Shift ${key}`;
}

export function altShortcut(key: string): string {
  if (isMac) {
    return key === 'Left' ? '⌥←' : `⌥${key}`;
  }
  return `Alt+${key}`;
}

export const fullscreenShortcut = isMac ? '⌃⌘F' : 'F11';
