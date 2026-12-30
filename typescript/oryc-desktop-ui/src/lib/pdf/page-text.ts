// Reads a PDF's text with where each piece sits, for finding quotes again.
import type { PDFDocumentProxy } from 'pdfjs-dist';
import { Util } from './pdf-engine';
import { indexPdfText, type PageText, type PdfTextIndex } from './anchor';

export async function readPdfText(
  pdf: PDFDocumentProxy,
): Promise<PdfTextIndex> {
  const context = document.createElement('canvas').getContext('2d')!;
  const pages: PageText[] = [];
  for (let number = 1; number <= pdf.numPages; number++) {
    const page = await pdf.getPage(number);
    const viewport = page.getViewport({ scale: 1 });
    const content = await page.getTextContent();
    const runs: PageText['runs'] = [];
    for (const item of content.items) {
      if (!('str' in item) || !item.str) continue;
      const [a, b, c, d, x, y] = Util.transform(
        viewport.transform,
        item.transform,
      ) as number[];
      const along = Math.hypot(a!, b!);
      const size = Math.hypot(c!, d!);
      if (!along || !size) continue;
      const style = content.styles[item.fontName];
      const family = style?.fontFamily ?? 'sans-serif';
      // Glyph widths differ, so measure how far into the item a character is.
      const measure = (value: string) => {
        context.font = `100px ${family}`;
        return context.measureText(value).width;
      };
      const text = item.str;
      let whole = 0;
      runs.push({
        text,
        x: x!,
        y: y!,
        dx: a! / along,
        dy: b! / along,
        length: item.width,
        size,
        ascent: style?.ascent || 0.8,
        share: (chars) => {
          whole ||= measure(text) || 1;
          return measure(text.slice(0, chars)) / whole;
        },
      });
    }
    pages.push({ width: viewport.width, height: viewport.height, runs });
  }
  return indexPdfText(pages);
}
