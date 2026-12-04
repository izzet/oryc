import type { ImageView, ImageZoomMode } from '../types';

export interface Point {
  x: number;
  y: number;
}
export interface Size {
  width: number;
  height: number;
}
export interface Transform extends Point {
  scale: number;
}
export type Rectangle = Point & Size;

export const initialView = (mode: ImageZoomMode = 'actual'): ImageView => ({
  mode,
  scale: 1,
  x: 0.5,
  y: mode === 'fit_width' ? 0 : 0.5,
});

export function initialViewFor(image: Size, viewport: Size, dpr: number) {
  const fits =
    image.width / dpr <= viewport.width &&
    image.height / dpr <= viewport.height;
  return initialView(fits ? 'actual' : 'fit_image');
}

const clamp = (value: number, min: number, max: number) =>
  Math.min(max, Math.max(min, value));

function position(image: Size, viewport: Size, scale: number, center: Point) {
  function offset(size: number, available: number, fraction: number) {
    const length = size * scale;
    return length <= available
      ? (available - length) / 2
      : clamp(available / 2 - length * fraction, available - length, 0);
  }
  return {
    x: offset(image.width, viewport.width, center.x),
    y: offset(image.height, viewport.height, center.y),
    scale,
  };
}

export function transformFor(
  image: Size,
  viewport: Size,
  view: ImageView,
  dpr: number,
): Transform {
  const width = viewport.width / image.width;
  const height = viewport.height / image.height;
  const scales: Record<ImageZoomMode, number> = {
    fit_width: width,
    fit_image: Math.min(width, height),
    fill: Math.max(width, height),
    actual: 1 / dpr,
    custom: view.scale / dpr,
  };
  const transform = position(image, viewport, scales[view.mode], view);
  if (view.mode === 'actual') {
    transform.x = Math.round(transform.x * dpr) / dpr;
    transform.y = Math.round(transform.y * dpr) / dpr;
  }
  return transform;
}

function centerFor(image: Size, viewport: Size, transform: Transform): Point {
  const axis = (side: number, available: number, offset: number) => {
    const length = side * transform.scale;
    if (length <= available) return 0.5;
    const bounded = clamp(offset, available - length, 0);
    return (available / 2 - bounded) / length;
  };
  return {
    x: axis(image.width, viewport.width, transform.x),
    y: axis(image.height, viewport.height, transform.y),
  };
}

export function zoomAround(
  image: Size,
  viewport: Size,
  transform: Transform,
  target: Point,
  factor: number,
  dpr: number,
): ImageView {
  const physical = clamp(transform.scale * factor * dpr, 0.01, 64);
  const scale = physical / dpr;
  const ratio = scale / transform.scale;
  return {
    mode: 'custom',
    scale: physical,
    ...centerFor(image, viewport, {
      x: target.x - (target.x - transform.x) * ratio,
      y: target.y - (target.y - transform.y) * ratio,
      scale,
    }),
  };
}

export function panBy(
  image: Size,
  viewport: Size,
  view: ImageView,
  transform: Transform,
  movement: Point,
): ImageView {
  return {
    ...view,
    ...centerFor(image, viewport, {
      ...transform,
      x: transform.x + movement.x,
      y: transform.y + movement.y,
    }),
  };
}

export function frameRectangle(
  image: Size,
  viewport: Size,
  transform: Transform,
  rect: Rectangle,
  dpr: number,
): ImageView {
  const scale = Math.min(
    transform.scale,
    Math.max(1, viewport.width - 16) / rect.width,
    Math.max(1, viewport.height - 16) / rect.height,
  );
  return {
    mode: 'custom',
    scale: scale * dpr,
    x: (rect.x + rect.width / 2) / image.width,
    y: (rect.y + rect.height / 2) / image.height,
  };
}

export function sourcePixel(
  image: Size,
  transform: Transform,
  point: Point,
  bound = false,
): Point | undefined {
  const x = Math.floor((point.x - transform.x) / transform.scale);
  const y = Math.floor((point.y - transform.y) / transform.scale);
  if (bound)
    return {
      x: clamp(x, 0, image.width - 1),
      y: clamp(y, 0, image.height - 1),
    };
  if (x < 0 || y < 0 || x >= image.width || y >= image.height) return undefined;
  return { x, y };
}

export function rectangleBetween(first: Point, second: Point): Rectangle {
  return {
    x: Math.min(first.x, second.x),
    y: Math.min(first.y, second.y),
    width: Math.abs(first.x - second.x) + 1,
    height: Math.abs(first.y - second.y) + 1,
  };
}
