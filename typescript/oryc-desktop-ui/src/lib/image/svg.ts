import { white } from '../../styles/tokens';
import type { Size } from './viewport';

const namespace = 'http://www.w3.org/2000/svg';

function decodeText(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer);
  let encoding = 'utf-8';
  if (bytes[0] === 0xff && bytes[1] === 0xfe) encoding = 'utf-16le';
  else if (bytes[0] === 0xfe && bytes[1] === 0xff) encoding = 'utf-16be';
  else {
    const start = String.fromCharCode(...bytes.subarray(0, 200));
    encoding =
      /^(?:\u00ef\u00bb\u00bf)?<\?xml[^>]*\sencoding=["']([\w.:-]+)/.exec(
        start,
      )?.[1] ?? encoding;
  }
  return new TextDecoder(encoding).decode(bytes);
}

/** The size the file gives itself, or else the size of its drawing area. */
function svgSize(root: SVGSVGElement): Size {
  // Percentages and font-relative lengths need a page around the drawing.
  const relative: number[] = [
    SVGLength.SVG_LENGTHTYPE_PERCENTAGE,
    SVGLength.SVG_LENGTHTYPE_EMS,
    SVGLength.SVG_LENGTHTYPE_EXS,
  ];
  const length = (value: SVGLength) =>
    relative.includes(value.unitType) ? 0 : value.value;
  const width = length(root.width.baseVal);
  const height = length(root.height.baseVal);
  const area = root.viewBox.baseVal;
  const ratio = area?.width && area.height ? area.width / area.height : 0;
  const size =
    width && height
      ? { width, height }
      : !ratio
        ? { width: width || 300, height: height || 150 }
        : width
          ? { width, height: width / ratio }
          : height
            ? { width: height * ratio, height }
            : { width: area.width, height: area.height };
  // Comments and measurements count whole pixels. Converting units can leave a
  // tiny fraction, which should not add one.
  const whole = (side: number) => Math.max(1, Math.ceil(side - 0.01));
  return { width: whole(size.width), height: whole(size.height) };
}

/**
 * Checks an SVG and makes it ready for an `<img>`, where its scripts and links to
 * other files do nothing. It gets a white background unless it sets its own.
 */
export function readSvg(buffer: ArrayBuffer): Size & { url: string } {
  const file = new DOMParser().parseFromString(
    decodeText(buffer),
    'image/svg+xml',
  );
  const failure = file.querySelector('parsererror');
  if (failure) {
    const reason = /error on line [^\n]+/.exec(
      failure.querySelector('div')?.textContent ?? '',
    )?.[0];
    throw new Error(`The SVG is not complete or valid (${reason ?? 'no XML'})`);
  }
  const root = file.documentElement;
  if (root.localName !== 'svg' || root.namespaceURI !== namespace)
    throw new Error(`Expected an <svg> with xmlns="${namespace}"`);
  const svg = root as unknown as SVGSVGElement;
  const size = svgSize(svg);
  // As text: the page's security policy leaves `svg.style` empty.
  let style = svg.getAttribute('style') ?? '';
  for (const side of ['width', 'height'] as const) {
    svg.setAttribute(side, String(size[side]));
    style += `;${side}:${size[side]}px!important;max-${side}:none!important`;
  }
  svg.setAttribute('style', style);
  const background = file.createElementNS(namespace, 'style');
  background.textContent = `:where(:root) { background: ${white} }`;
  svg.prepend(background);
  // Engines let a page read colors back from a data URL in cases where they
  // refuse for a blob, such as a drawing with HTML labels.
  const url = `data:image/svg+xml,${encodeURIComponent(new XMLSerializer().serializeToString(svg))}`;
  return { ...size, url };
}
