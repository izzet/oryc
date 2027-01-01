import type { DocumentFormat } from '../types';
import { drawMermaid } from './mermaid';
import { decodeText, readSvg } from './svg';
import type { Point, Rectangle, Size } from './viewport';

export type ImageFormat = Exclude<DocumentFormat, 'pdf' | 'markdown'>;
type PixelFormat = Exclude<ImageFormat, 'svg' | 'mermaid'>;

/** An opened image. SVG and Mermaid stay drawings, sharp at every zoom. */
export interface Picture extends Size {
  source: ImageBitmap | HTMLImageElement;
  close(): void;
}

export interface Pixel extends Point {
  /** Missing where the engine does not let the page read colors back. */
  rgba?: [number, number, number, number];
}

const maxPixels = 64 * 1024 * 1024;
const pngSignature = [137, 80, 78, 71, 13, 10, 26, 10];

function pngSize(bytes: Uint8Array, data: DataView): Size | undefined {
  if (
    bytes.length < 33 ||
    !pngSignature.every((byte, index) => bytes[index] === byte) ||
    data.getUint32(8) !== 13 ||
    data.getUint32(12) !== 0x49484452
  )
    return undefined;
  for (let offset = 8; offset + 12 <= bytes.length;) {
    const length = data.getUint32(offset);
    if (offset + length + 12 > bytes.length) break;
    if (data.getUint32(offset + 4) === 0x49454e44 && length === 0)
      return { width: data.getUint32(16), height: data.getUint32(20) };
    offset += length + 12;
  }
}

function jpegSize(bytes: Uint8Array, data: DataView): Size | undefined {
  if (bytes[0] !== 0xff || bytes[1] !== 0xd8) return undefined;
  let end = bytes.length - 2;
  while (end > 1 && (bytes[end] !== 0xff || bytes[end + 1] !== 0xd9)) end--;
  if (end <= 1) return undefined;
  for (let offset = 2; offset + 4 <= end;) {
    if (bytes[offset++] !== 0xff) break;
    while (bytes[offset] === 0xff && offset < end) offset++;
    const marker = bytes[offset++];
    if (marker === 0xd9 || marker === 0xda || offset + 2 > end) break;
    const length = data.getUint16(offset);
    if (length < 2 || offset + length > end) break;
    if (
      marker >= 0xc0 &&
      marker <= 0xcf &&
      ![0xc4, 0xc8, 0xcc].includes(marker)
    ) {
      if (length < 8) break;
      return {
        width: data.getUint16(offset + 5),
        height: data.getUint16(offset + 3),
      };
    }
    offset += length;
  }
}

function webpSize(bytes: Uint8Array, data: DataView): Size | undefined {
  if (
    bytes.length < 25 ||
    data.getUint32(0) !== 0x52494646 ||
    data.getUint32(8) !== 0x57454250
  )
    return undefined;
  const end = data.getUint32(4, true) + 8;
  const length = data.getUint32(16, true);
  if (end > bytes.length || end < 20 + length) return undefined;
  const chunk = data.getUint32(12);
  if (chunk === 0x56503858 && length >= 10) {
    const uint24 = (offset: number) =>
      bytes[offset] | (bytes[offset + 1] << 8) | (bytes[offset + 2] << 16);
    return { width: uint24(24) + 1, height: uint24(27) + 1 };
  }
  if (chunk === 0x5650384c && length >= 5 && bytes[20] === 0x2f) {
    const bits = data.getUint32(21, true);
    return { width: (bits & 0x3fff) + 1, height: ((bits >>> 14) & 0x3fff) + 1 };
  }
  if (
    chunk === 0x56503820 &&
    length >= 10 &&
    bytes[23] === 0x9d &&
    bytes[24] === 0x01 &&
    bytes[25] === 0x2a
  )
    return {
      width: data.getUint16(26, true) & 0x3fff,
      height: data.getUint16(28, true) & 0x3fff,
    };
}

export function imageSize(buffer: ArrayBuffer, format: PixelFormat): Size {
  const bytes = new Uint8Array(buffer);
  const data = new DataView(buffer);
  const size = { png: pngSize, jpeg: jpegSize, webp: webpSize }[format](
    bytes,
    data,
  );
  if (!size || !size.width || !size.height)
    throw new Error(`Expected a complete ${format.toUpperCase()} image`);
  if (
    size.width * size.height > maxPixels ||
    Math.max(size.width, size.height) > 32768
  )
    throw new Error(
      'Image exceeds the viewer limit of 64 megapixels or 32,768 pixels per side',
    );
  return size;
}

async function loadSvg(text: string): Promise<Picture> {
  const { url, width, height } = readSvg(text);
  const source = new Image();
  await new Promise<void>((resolve, reject) => {
    source.onload = () => resolve();
    source.onerror = () => reject(new Error('The SVG could not be drawn'));
    source.src = url;
  });
  return { width, height, source, close: () => {} };
}

export async function decodeImage(
  buffer: ArrayBuffer,
  format: ImageFormat,
): Promise<Picture> {
  if (format === 'svg') return loadSvg(decodeText(buffer));
  if (format === 'mermaid')
    return loadSvg(await drawMermaid(decodeText(buffer)));
  imageSize(buffer, format);
  const source = await createImageBitmap(
    new Blob([buffer], { type: `image/${format}` }),
  );
  // Not the size in the header: a photo may be stored on its side.
  const { width, height } = source;
  return { width, height, source, close: () => source.close() };
}

export async function pictureToPngBlob(
  picture: Picture,
  region?: Rectangle,
): Promise<Blob> {
  const canvas = document.createElement('canvas');
  canvas.width = region?.width ?? picture.width;
  canvas.height = region?.height ?? picture.height;
  const context = canvas.getContext('2d');
  if (!context) throw new Error('Could not initialize image canvas');
  context.drawImage(
    picture.source,
    region?.x ?? 0,
    region?.y ?? 0,
    canvas.width,
    canvas.height,
    0,
    0,
    canvas.width,
    canvas.height,
  );
  return new Promise((resolve, reject) => {
    canvas.toBlob((blob) => {
      canvas.width = 0;
      canvas.height = 0;
      if (blob) resolve(blob);
      else reject(new Error('Could not encode PNG image'));
    }, 'image/png');
  });
}

function samplingContext() {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 1;
  const context = canvas.getContext('2d', { willReadFrequently: true })!;
  context.imageSmoothingEnabled = false;
  return context;
}

export class PixelSampler {
  private context = samplingContext();

  sample(picture: Picture, point: Point): Pixel {
    const ctx = this.context;
    ctx.clearRect(0, 0, 1, 1);
    ctx.drawImage(picture.source, point.x, point.y, 1, 1, 0, 0, 1, 1);
    try {
      const [r, g, b, alpha] = ctx.getImageData(0, 0, 1, 1).data;
      return { ...point, rgba: [r, g, b, alpha] };
    } catch {
      // WebKit refuses for an SVG with HTML labels, and for this canvas from then on.
      this.context = samplingContext();
      return { ...point };
    }
  }
}

export function colorText(pixel: Pixel, format: 'hex' | 'rgb'): string {
  if (!pixel.rgba) return '—';
  const [r, g, b, alpha] = pixel.rgba;
  if (format === 'rgb')
    return alpha === 255
      ? `rgb(${r}, ${g}, ${b})`
      : `rgba(${r}, ${g}, ${b}, ${Number((alpha / 255).toFixed(3))})`;
  const channels = alpha === 255 ? [r, g, b] : pixel.rgba;
  return (
    '#' +
    channels
      .map((channel) => channel.toString(16).padStart(2, '0'))
      .join('')
      .toUpperCase()
  );
}
