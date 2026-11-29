export type Target =
  | { kind: 'local'; path: string }
  | {
      kind: 'remote';
      host: string;
      path: string;
      user?: string | null;
      port?: number | null;
    };
export interface View {
  page: number;
  fraction: number;
  zoom: string;
  rotation: number;
  color: string;
}
export const defaultView = (): View => ({
  page: 1,
  fraction: 0,
  zoom: 'page-width',
  rotation: 0,
  color: 'original',
});
export type DocumentStatus =
  | 'opening'
  | 'connecting'
  | 'reading'
  | 'downloading'
  | 'ready'
  | 'watching'
  | 'waiting'
  | 'reconnecting'
  | 'disconnected'
  | 'unavailable'
  | 'invalid';
export interface DocumentInfo {
  id: string;
  target: Target;
  name: string;
  status: DocumentStatus;
  detail: string;
  generation: number;
  revision: number;
  snapshot: string | null;
  confirmed: string | null;
  view: View;
}
export interface Recent {
  id: string;
  target: Target;
  name: string;
  opened: number;
  view: View;
}
export interface Settings {
  poll_ms: number;
  verify_ms: number;
  max_mb: number;
  theme: string;
}
export interface Challenge {
  id: string;
  owner: string;
  kind: string;
  title: string;
  detail: string;
  prompts: { label: string; echo: boolean }[];
}
export interface State {
  document: DocumentInfo | null;
  challenges: Challenge[];
  recents: Recent[];
  settings: Settings;
  warning: string | null;
}
export interface Browser {
  id: string;
  host: string;
  path: string;
}
export interface Entry {
  name: string;
  path: string;
  directory: boolean;
  size: number | null;
}
