export type Target =
  | { kind: 'local'; path: string }
  | {
      kind: 'remote';
      host: string;
      path: string;
      user?: string | null;
      port?: number | null;
    };
export type DocumentFormat =
  'pdf' | 'png' | 'jpeg' | 'webp' | 'svg' | 'mermaid' | 'markdown';
export interface MarkdownView {
  source: boolean;
  fraction: number;
  wide?: boolean;
  zoom?: number;
}
export type ImageZoomMode =
  'fit_width' | 'fit_image' | 'fill' | 'actual' | 'custom';
export interface ImageView {
  mode: ImageZoomMode;
  scale: number;
  x: number;
  y: number;
}

export interface View {
  page: number;
  fraction: number;
  zoom: string;
  rotation: number;
  image?: ImageView;
  markdown?: MarkdownView;
}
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
export interface Rectangle {
  x: number;
  y: number;
  width: number;
  height: number;
}
export type Anchor =
  | { kind: 'image'; rect: Rectangle }
  | { kind: 'pdf'; page: number; rect: Rectangle | null }
  | { kind: 'markdown'; heading: string };

export interface PercentRect {
  x: number;
  y: number;
  width: number;
  height: number;
}
export type CommentStatus = 'open' | 'resolved';
export type CommentAuthor = 'user' | 'agent';
export type CommentAnchor =
  | { kind: 'image'; rect: Rectangle }
  | {
      kind: 'pdf';
      page: number;
      rect?: PercentRect | null;
      rects?: PercentRect[];
      quote?: string | null;
      /** Text just before and after the quote, to tell repeats apart. */
      prefix?: string | null;
      suffix?: string | null;
    }
  | {
      kind: 'markdown';
      heading?: string | null;
      quote?: string | null;
      occurrence?: number | null;
    };
export interface CommentReply {
  id: string;
  author: CommentAuthor;
  body: string;
  created_at: number;
}
export interface CommentMove {
  by: CommentAuthor;
  at: number;
  /** Where the comment was first put. */
  from: CommentAnchor;
}
export interface Comment {
  id: string;
  status: CommentStatus;
  author: CommentAuthor;
  anchor: CommentAnchor;
  moved?: CommentMove | null;
  body: string;
  created_at: number;
  updated_at: number;
  replies?: CommentReply[];
}

export interface DocumentInfo {
  id: string;
  oryc_id: string;
  target: Target;
  name: string;
  format: DocumentFormat;
  status: DocumentStatus;
  detail: string;
  generation: number;
  revision: number;
  snapshot: string | null;
  confirmed: string | null;
  annotation: {
    token: string;
    anchor: Anchor;
    message: string | null;
  } | null;
  navigation: { token: string; anchor: Anchor } | null;
  comments: Comment[];
  view: View;
  asset_root: string | null;
}
export interface Recent {
  id: string;
  target: Target;
  name: string;
  opened: number;
  view: View;
}
export type PageColors = 'original' | 'night' | 'contrast';
export interface Settings {
  poll_ms: number;
  verify_ms: number;
  max_mb: number;
  theme: string;
  page_colors: PageColors;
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
  recolor_pages: boolean;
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
