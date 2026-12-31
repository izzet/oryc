const isMac =
  typeof navigator !== 'undefined' &&
  /(Mac|iPhone|iPad|iPod)/i.test(navigator.platform || navigator.userAgent);

export const isLinux =
  typeof navigator !== 'undefined' && /Linux/i.test(navigator.platform);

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
