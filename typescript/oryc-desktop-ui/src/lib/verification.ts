import { invoke } from '@tauri-apps/api/core';
import { nightContrast } from '../styles/tokens';
import type { State, Target } from './types';
export interface Plan {
  directory: string;
  remote: boolean;
  remote_host: string | null;
  remote_dir: string | null;
  child: boolean;
  process_id: number;
  window_label: string;
  single_process_windows: boolean;
  fixture_port: number | null;
  fingerprint: string | null;
}
export async function verify(plan: Plan) {
  const results: string[] = [];
  const wait = (ms: number) =>
    new Promise((resolve) => setTimeout(resolve, ms));
  const state = () => invoke<State>('state');
  const anchorCommand = async (
    command: 'annotate' | 'show',
    ...args: string[]
  ) =>
    invoke('test_step', {
      action: `cli_${command}`,
      report: JSON.stringify([
        '--id',
        (await state()).document!.oryc_id,
        ...args,
      ]),
    });
  const commentCommand = async (subcommand: string, ...args: string[]) =>
    invoke('test_step', {
      action: 'cli_comment',
      report: JSON.stringify([
        subcommand,
        '--id',
        (await state()).document!.oryc_id,
        ...args,
      ]),
    });
  const annotate = (...args: string[]) => anchorCommand('annotate', ...args);
  const show = (...args: string[]) => anchorCommand('show', ...args);
  async function submitCommentComposer(body: string) {
    const field = document.querySelector<HTMLTextAreaElement>(
      '.comment-composer textarea',
    );
    if (!field) throw new Error('Missing comment composer textarea');
    field.value = body;
    field.dispatchEvent(new Event('input', { bubbles: true }));
    (
      document.querySelector('.comment-composer') as HTMLFormElement
    ).requestSubmit();
  }
  const check = (condition: boolean, message: string) => {
    if (!condition) throw new Error(message);
    results.push(message);
  };
  const progress = async (message: string) =>
    invoke('test_step', { action: 'progress', report: message });
  async function until(
    test: () => Promise<boolean> | boolean,
    message: string,
    timeout = 45000,
  ) {
    const start = Date.now();
    while (Date.now() - start < timeout) {
      if (await test()) return;
      await wait(100);
    }
    throw new Error(`Timed out: ${message}`);
  }
  function input(label: string, value: string) {
    const el = document.querySelector<HTMLInputElement>(
      `input[aria-label="${label}"]`,
    );
    if (!el) throw new Error(`Missing input ${label}`);
    el.value = value;
    el.dispatchEvent(new Event('change', { bubbles: true }));
  }
  function press(
    key: string,
    options: KeyboardEventInit = {},
    target: EventTarget = window,
  ) {
    target.dispatchEvent(
      new KeyboardEvent('keydown', {
        key,
        bubbles: true,
        cancelable: true,
        ...options,
      }),
    );
  }
  function type(field: HTMLInputElement | HTMLTextAreaElement, value: string) {
    field.value = value;
    field.dispatchEvent(new Event('input', { bubbles: true }));
  }
  const live = `${plan.directory}/live.pdf`;
  try {
    if (plan.child) {
      await until(
        async () => !!(await state()).document?.confirmed,
        'child window first render',
      );
      check(
        (await state())
          .document!.target.path.toLowerCase()
          .endsWith('launch screenshot.png'),
        'CLI opened the requested image in the new window',
      );
      const region = () => document.querySelector('.image-annotation-region');
      await until(
        () =>
          !!region() &&
          document
            .querySelector('.annotation-message')
            ?.textContent?.includes('Generated from the Oryc CLI') === true,
        'annotation sent to the named image',
      );
      const width = region()!.getBoundingClientRect().width;
      document
        .querySelector<HTMLButtonElement>('[aria-label="Zoom in"]')!
        .click();
      await until(
        () => (region()?.getBoundingClientRect().width ?? 0) > width,
        'annotation scaled with zoom',
      );
      check(
        true,
        'CLI annotation appears in the named window and scales with the image',
      );
      document
        .querySelector<HTMLButtonElement>('[aria-label="Dismiss annotation"]')!
        .click();
      await until(() => !region(), 'dismissed annotation');
      check(
        (await state()).document?.annotation === null,
        'Annotation can be dismissed',
      );
      check(
        !document.querySelector('.tab-strip'),
        'Window has no document tabs',
      );
      await invoke('test_step', {
        action: 'report',
        report: JSON.stringify({ passed: true, results }),
      });
      return;
    }
    await progress('Opening local fixture');
    const id = await invoke<string>('open_document', {
      target: { kind: 'local', path: live } satisfies Target,
    });
    await until(async () => {
      const t = (await state()).document;
      return (
        !!t?.confirmed &&
        t.status === 'watching' &&
        document.querySelectorAll('.pdf-scroller:not(.staged) canvas').length >
          0
      );
    }, 'first render');
    check(
      document.querySelectorAll('.textLayer').length > 0,
      'Selectable PDF text layer rendered',
    );
    // The title bar and native controls take the theme from the window, not CSS.
    check(
      matchMedia('(prefers-color-scheme: dark)').matches,
      'The window starts in the app theme',
    );
    const fitWidth = Array.from(document.querySelectorAll('button')).find(
      (button) => button.textContent?.trim() === 'Fit width',
    )!;
    fitWidth.click();
    const readingArea = document.querySelector<HTMLDivElement>(
      '.pdf-scroller:not(.staged)',
    )!;
    const firstPage = readingArea.querySelector<HTMLElement>('.page')!;
    const nextPage = firstPage.nextElementSibling as HTMLElement;
    const fitsWidth = () => {
      const readingArea = document.querySelector<HTMLDivElement>(
        '.pdf-scroller:not(.staged)',
      )!;
      const firstPage = readingArea.querySelector<HTMLElement>('.page')!;
      return (
        Math.abs(
          firstPage.getBoundingClientRect().width - readingArea.clientWidth,
        ) <= 2 && readingArea.scrollWidth <= readingArea.clientWidth + 1
      );
    };
    await until(fitsWidth, 'seamless fit width');
    const pageGap =
      nextPage.getBoundingClientRect().top -
      firstPage.getBoundingClientRect().bottom;
    check(
      pageGap >= 3 &&
        pageGap <= 5 &&
        getComputedStyle(firstPage).borderTopWidth === '0px' &&
        getComputedStyle(firstPage).boxShadow === 'none',
      'Continuous pages fill the reading width with a small gap and no borders or shadows',
    );
    const outlineToggle = document.querySelector<HTMLButtonElement>(
      'button[title^="Document outline ("]',
    )!;
    const fullWidth = firstPage.getBoundingClientRect().width;
    outlineToggle.click();
    await until(
      () =>
        fitsWidth() &&
        document
          .querySelector<HTMLElement>('.pdf-scroller:not(.staged) .page')!
          .getBoundingClientRect().width <
          fullWidth - 100,
      'fit width with outline open',
    );
    outlineToggle.click();
    await until(
      () =>
        fitsWidth() &&
        Math.abs(firstPage.getBoundingClientRect().width - fullWidth) <= 2,
      'fit width with outline closed',
    );
    check(true, 'Fit width follows reading-area resizing');
    window.dispatchEvent(
      new KeyboardEvent('keydown', {
        key: 'b',
        ctrlKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    await until(
      () => !!document.querySelector('.reader .outline'),
      'Ctrl+B opened PDF outline',
    );
    window.dispatchEvent(
      new KeyboardEvent('keydown', {
        key: 'b',
        ctrlKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    await until(
      () => !document.querySelector('.reader .outline'),
      'Ctrl+B closed PDF outline',
    );
    check(true, 'Ctrl+B toggles the PDF outline sidebar');
    press('f', { ctrlKey: true });
    await until(
      () => !!document.querySelector('.reader #find-input'),
      'Ctrl+F opened PDF search',
    );
    press('Escape');
    await until(
      () => !document.querySelector('.reader #find-input'),
      'Escape closed PDF search',
    );
    const pageWidth = () =>
      document
        .querySelector<HTMLElement>('.pdf-scroller:not(.staged) .page')!
        .getBoundingClientRect().width;
    const widthBeforeZoom = pageWidth();
    press('=', { ctrlKey: true });
    await until(
      () => pageWidth() > widthBeforeZoom * 1.05,
      'Ctrl+= zoomed the PDF in',
    );
    press('-', { ctrlKey: true });
    await until(
      () => Math.abs(pageWidth() - widthBeforeZoom) <= 3,
      'Ctrl+- zoomed the PDF back out',
    );
    fitWidth.click();
    await until(fitsWidth, 'fit width after zooming with the keyboard');
    check(true, 'PDF search and zoom work from the keyboard');
    await progress('Checking menus');
    {
      // Measured from layout: matches(':popover-open') can say closed while the
      // element is still on screen when the web view has no popover support.
      const shown = (element: Element) => element.getClientRects().length > 0;
      const popovers = () =>
        Array.from(document.querySelectorAll<HTMLElement>('[popover]'));
      check(
        popovers().length > 1 && !popovers().some(shown),
        'Menus and status details stay hidden until opened',
      );
      const triggers = Array.from(
        document.querySelectorAll<HTMLButtonElement>('.menu-trigger'),
      );
      for (const trigger of triggers) {
        const list = document.getElementById(
          trigger.getAttribute('popovertarget')!,
        )!;
        trigger.click();
        await until(() => shown(list), 'menu opened');
        const bounds = list.getBoundingClientRect();
        const anchor = trigger.getBoundingClientRect();
        check(
          popovers().filter(shown).length === 1 &&
            getComputedStyle(list).display === 'grid' &&
            Math.abs(bounds.top - anchor.bottom - 4) < 1 &&
            Math.min(
              Math.abs(bounds.left - anchor.left),
              Math.abs(bounds.right - anchor.right),
            ) < 1 &&
            list.contains(
              document.elementFromPoint(
                bounds.left + bounds.width / 2,
                bounds.top + bounds.height / 2,
              ),
            ),
          'A menu opens alone, under its button and above the document',
        );
      }
      const last = triggers.at(-1)!;
      last.click();
      await until(
        () => !popovers().some(shown),
        'menu closed by its own button',
      );
      check(true, 'Clicking an open menu button closes the menu');
    }
    const pdfPrintButton = document.querySelector<HTMLButtonElement>(
      '.reader .toolbar button[title^="Print document ("]',
    );
    check(
      Boolean(pdfPrintButton && !pdfPrintButton.disabled),
      'PDF toolbar exposes an enabled Print action',
    );
    {
      const originalPrint = window.print;
      let printCalls = 0;
      window.print = () => {
        printCalls += 1;
      };
      try {
        pdfPrintButton!.click();
        await until(() => printCalls === 1, 'PDF print pages prepared');
        const expectedPages = Number(
          document
            .querySelector<HTMLInputElement>('input[aria-label="Page number"]')!
            .getAttribute('max'),
        );
        const printImages = Array.from(
          document.querySelectorAll<HTMLImageElement>(
            '.pdf-print-pages .pdf-print-sheet img.pdf-print-page',
          ),
        );
        check(
          expectedPages > 1 &&
            printImages.length === expectedPages &&
            printImages.every(
              (img) =>
                img.complete && img.naturalWidth > 0 && img.naturalHeight > 0,
            ),
          'PDF Print renders every page at print resolution before invoking window.print()',
        );
        const printedPdfBytes = await invoke<number>('test_export_pdf', {
          file: 'printed-pdf.pdf',
        });
        check(
          printedPdfBytes > 1000,
          'PDF print layout produces a valid PDF via WebView2 PrintToPdf',
        );
        window.dispatchEvent(new Event('afterprint'));
        await until(
          () =>
            document.querySelectorAll('.pdf-print-pages .pdf-print-sheet')
              .length === 0,
          'PDF print pages cleaned up after printing',
        );
        check(true, 'PDF print cleans up temporary page images on afterprint');
      } finally {
        window.print = originalPrint;
        window.dispatchEvent(new Event('afterprint'));
      }
    }
    await progress('Checking citation previews');
    // Recents deliberately survive earlier harness runs in the isolated test profile.
    input('Page number', '1');
    await wait(600);
    const citation = (label: string) =>
      document.querySelector<HTMLAnchorElement>(
        `.pdf-scroller:not(.staged) a[data-citation-preview="true"][aria-label="Reference ${label}"]`,
      );
    await until(
      () => !!citation('1') && !!citation('2') && !!citation('4'),
      'citation classification',
    );
    // Never the same spot twice in a row: a hover comes from a mouse that moved.
    let mouseAt = { clientX: 0, clientY: 0 };
    let nudge = 0;
    const hover = (anchor: HTMLAnchorElement) => {
      const bounds = anchor.getBoundingClientRect();
      nudge = 1 - nudge;
      mouseAt = {
        clientX: Math.round(bounds.left + bounds.width / 2) + nudge,
        clientY: Math.round(bounds.top + bounds.height / 2),
      };
      anchor.dispatchEvent(
        new PointerEvent('pointerover', {
          bubbles: true,
          pointerType: 'mouse',
          ...mouseAt,
        }),
      );
    };
    const firstCitation = citation('1')!;
    hover(firstCitation);
    await until(
      () => !!document.querySelector('.citation-preview'),
      'hover preview',
    );
    check(
      document
        .querySelector('.citation-text')!
        .textContent!.includes('Unique entry 1'),
      'Hover resolved the correct reference in a two-column bibliography',
    );
    check(
      Number(
        document.querySelector<HTMLInputElement>(
          'input[aria-label="Page number"]',
        )!.value,
      ) === 1,
      'Hover preserved the reading page',
    );
    check(
      !document.querySelector('.page .citation-preview'),
      'Preview renders outside the page inversion filter',
    );
    check(
      document
        .querySelector('.citation-selector')
        ?.textContent?.replace(/\s/g, '') === '[1]' &&
        getComputedStyle(document.querySelector('.citation-heading')!)
          .borderBottomStyle === 'solid',
      'Single-reference previews use the same bracketed header and divider as groups',
    );
    const previewBounds = document
      .querySelector('.citation-preview')!
      .getBoundingClientRect();
    const headerBounds = document
      .querySelector('.citation-heading')!
      .getBoundingClientRect();
    check(
      Math.abs(
        headerBounds.left -
          previewBounds.left -
          (previewBounds.right - headerBounds.right),
      ) <= 1,
      'Popover header has equal left and right padding without an empty scrollbar gutter',
    );
    const raisedAnnotation = document.createElement('div');
    raisedAnnotation.style.cssText =
      'position:absolute;inset:0;z-index:2147483647;background:red';
    document
      .querySelector('.pdf-scroller:not(.staged)')!
      .append(raisedAnnotation);
    try {
      const card = document.querySelector<HTMLElement>('.citation-preview')!;
      const rect = card.getBoundingClientRect();
      check(
        card.contains(
          document.elementFromPoint(
            rect.left + rect.width / 2,
            rect.top + rect.height / 2,
          ),
        ),
        'PDF annotation z-indexes cannot cover the citation preview',
      );
    } finally {
      raisedAnnotation.remove();
    }
    firstCitation.dispatchEvent(
      new PointerEvent('pointerout', { bubbles: true, pointerType: 'mouse' }),
    );
    await wait(80);
    const hoverCard = document.querySelector<HTMLElement>('.citation-preview')!;
    hoverCard.dispatchEvent(
      new PointerEvent('pointerenter', { pointerType: 'mouse' }),
    );
    await wait(250);
    check(
      !!document.querySelector('.citation-preview'),
      'Moving into the hovered card keeps it open without pinning',
    );
    hoverCard.dispatchEvent(
      new PointerEvent('pointerleave', { pointerType: 'mouse' }),
    );
    await until(
      () => !document.querySelector('.citation-preview'),
      'leaving the preview dismisses it',
    );
    hover(firstCitation);
    await until(
      () => !!document.querySelector('.citation-preview'),
      'hover preview before keyboard access',
    );
    firstCitation.focus();
    document.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }),
    );
    check(
      document.activeElement ===
        document.querySelector('.citation-preview button'),
      'Keyboard Tab reaches preview actions',
    );
    // Exercise copy success/failure without touching the user's system clipboard.
    const clipboardDescriptor = Object.getOwnPropertyDescriptor(
      navigator,
      'clipboard',
    );
    let copiedText = '';
    try {
      Object.defineProperty(navigator, 'clipboard', {
        configurable: true,
        value: {
          writeText: async (text: string) => {
            copiedText = text;
          },
        },
      });
      const copyButton = [
        ...document.querySelectorAll<HTMLButtonElement>(
          '.citation-preview button',
        ),
      ].find((b) => b.textContent?.startsWith('Copy '))!;
      copyButton.click();
      await until(
        () =>
          document.querySelector('.citation-status')?.textContent === 'Copied',
        'copy success status',
      );
      check(
        copiedText.includes('Unique entry 1'),
        'Copy sends only the selected reference text to the clipboard API',
      );
      Object.defineProperty(navigator, 'clipboard', {
        configurable: true,
        value: {
          writeText: async () => {
            throw new Error('Clipboard unavailable');
          },
        },
      });
      copyButton.click();
      await until(
        () =>
          document
            .querySelector('.citation-status')
            ?.textContent?.includes('Copy failed') ?? false,
        'copy failure status',
      );
      check(true, 'Clipboard failure offers selectable reference text');
    } finally {
      if (clipboardDescriptor)
        Object.defineProperty(navigator, 'clipboard', clipboardDescriptor);
      else Reflect.deleteProperty(navigator, 'clipboard');
    }
    document.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }),
    );
    await until(
      () => !document.querySelector('.citation-preview'),
      'Escape dismissal',
    );
    await wait(450);
    check(
      !document.querySelector('.citation-preview'),
      'Escape dismissed the card without reopening it on restored focus',
    );
    check(
      document.activeElement === firstCitation,
      'Escape restored source focus',
    );
    const sourceScroller = document.querySelector<HTMLElement>(
      '.pdf-scroller:not(.staged)',
    )!;
    const sourceScrollTop = sourceScroller.scrollTop;
    firstCitation.click();
    await until(
      () =>
        Number(
          document.querySelector<HTMLInputElement>(
            'input[aria-label="Page number"]',
          )!.value,
        ) === 6,
      'citation click navigates directly',
    );
    check(
      !document.querySelector('.citation-preview'),
      'Clicking a citation navigates directly and dismisses the preview',
    );
    const backButton = [
      ...document.querySelectorAll<HTMLButtonElement>('.toolbar button'),
    ].find((button) => button.textContent?.trim() === '← Back')!;
    check(!backButton.disabled, 'Back is available after an internal jump');
    backButton.click();
    await until(
      () => Math.abs(sourceScroller.scrollTop - sourceScrollTop) < 3,
      'Back restores the source position',
    );
    check(backButton.disabled, 'Back is disabled after returning');
    firstCitation.click();
    await until(
      () =>
        document.querySelector<HTMLInputElement>(
          'input[aria-label="Page number"]',
        )!.value === '6',
      'second citation jump',
    );
    window.dispatchEvent(
      new KeyboardEvent('keydown', {
        key: 'ArrowLeft',
        altKey: true,
        bubbles: true,
      }),
    );
    await until(
      () => Math.abs(sourceScroller.scrollTop - sourceScrollTop) < 3,
      'Alt+Left restores the source position',
    );
    check(backButton.disabled, 'Alt+Left consumes the previous position');
    input('Page number', '1');
    await until(
      () => !!citation('1') && !!citation('2'),
      'citations after direct navigation',
    );
    await wait(600);
    hover(citation('1')!);
    hover(citation('2')!);
    await until(
      () =>
        document
          .querySelector('.citation-text')
          ?.textContent?.includes('Unique entry 2') ?? false,
      'latest hover request',
    );
    check(
      !document
        .querySelector('.citation-text')!
        .textContent!.includes('Unique entry 1'),
      'Later citation requests supersede earlier requests',
    );
    const go = [
      ...document.querySelectorAll<HTMLButtonElement>(
        '.citation-preview button',
      ),
    ].find((b) => b.textContent === 'Go to reference')!;
    go.click();
    await until(
      () =>
        Number(
          document.querySelector<HTMLInputElement>(
            'input[aria-label="Page number"]',
          )!.value,
        ) === 6,
      'go to reference',
    );
    check(
      !document.querySelector('.citation-preview'),
      'Go to reference navigated and dismissed the card',
    );
    input('Page number', '1');
    await until(() => !!citation('4'), 'return to citation');
    await wait(600);
    hover(citation('4')!);
    await until(
      () => !!document.querySelector('.citation-preview'),
      'right-column reference',
    );
    check(
      document
        .querySelector('.citation-text')!
        .textContent!.includes('Unique entry 4'),
      'Right-column reference did not merge the left column',
    );
    input('Zoom percent', '110');
    await until(
      () => !document.querySelector('.citation-preview'),
      'zoom dismisses stale anchor',
    );
    for (const appearance of ['night', 'contrast', 'original'] as const) {
      const previous = document.querySelector('.pdf-scroller:not(.staged)');
      const choice = {
        night: 'Night mode',
        contrast: 'High contrast',
        original: 'Document colors',
      }[appearance];
      Array.from(
        document.querySelectorAll<HTMLButtonElement>('.reader .toolbar button'),
      )
        .find((button) => button.textContent?.trim() === choice)!
        .click();
      await until(() => {
        const classes = document.querySelector('.pdf-host')!.classList;
        return (
          classes.contains('night') === (appearance === 'night') &&
          classes.contains('contrast') === (appearance === 'contrast') &&
          !!citation('1')
        );
      }, `citation in ${appearance} appearance`);
      check(
        document.querySelector('.pdf-scroller:not(.staged)') === previous,
        `Choosing ${appearance} appearance did not reload the document`,
      );
      // A recolored page has no filter, so look at the paper its canvas shows.
      if (document.querySelector('.pdf-host[data-recolored]')) {
        const paper = {
          night: Math.round((255 * (1 - nightContrast)) / 2),
          contrast: 0,
          original: 255,
        }[appearance];
        await until(() => {
          const pages = [
            ...document.querySelectorAll<HTMLCanvasElement>(
              '.pdf-scroller:not(.staged) .canvasWrapper canvas',
            ),
          ];
          return (
            pages.length > 0 &&
            pages.every(
              (page) =>
                page.getContext('2d')!.getImageData(1, 1, 1, 1).data[0] ===
                paper,
            )
          );
        }, `page colors in ${appearance} appearance`);
        results.push(`Pages are drawn in ${appearance} colors`);
      } else if (appearance === 'night') {
        check(
          getComputedStyle(
            document.querySelector('.pdf-scroller:not(.staged) .page')!,
          ).filter.includes(`contrast(${nightContrast})`),
          'Night mode filters pages by the contrast token',
        );
      }
      await wait(400);
      hover(citation('1')!);
      await until(
        () => !!document.querySelector('.citation-preview'),
        `preview in ${appearance} appearance`,
      );
      check(
        getComputedStyle(document.querySelector('.citation-preview')!)
          .filter === 'none',
        `Preview remains outside PDF filters in ${appearance} appearance`,
      );
      document.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }),
      );
    }
    const app = document.querySelector<HTMLElement>('.app')!;
    const dialog = document.createElement('div');
    dialog.className = 'dialog';
    app.append(dialog);
    check(
      getComputedStyle(dialog).color === getComputedStyle(app).color &&
        getComputedStyle(dialog).fontFamily ===
          getComputedStyle(app).fontFamily,
      'PDF.js styles leave app dialogs alone',
    );
    dialog.remove();
    for (const list of document.querySelectorAll<HTMLElement>(
      '.reader .menu-list',
    )) {
      list.showPopover();
      check(
        Array.from(list.querySelectorAll('button')).every(
          (button) => button.getBoundingClientRect().height < 48,
        ),
        'Menu items keep their natural height',
      );
      list.hidePopover();
    }
    // PR #5 makes fit modes recompute after outline/window resizing. Validate
    // current anchor geometry after that recomputation, not the old page spacing.
    fitWidth.click();
    await until(fitsWidth, 'fit width before citation resize checks');
    await wait(600);
    hover(citation('1')!);
    await until(
      () => !!document.querySelector('.citation-preview'),
      'preview before fit resize',
    );
    outlineToggle.click();
    await until(
      () =>
        fitsWidth() &&
        document
          .querySelector<HTMLElement>('.pdf-scroller:not(.staged) .page')!
          .getBoundingClientRect().width <
          fullWidth - 100,
      'fit resize with citation open',
    );
    await until(
      () => !document.querySelector('.citation-preview'),
      'fit scale change dismisses the old anchor',
    );
    await wait(400);
    hover(citation('1')!);
    await until(
      () => !!document.querySelector('.citation-preview'),
      'preview after fit resize',
    );
    const previewFits = () => {
      const card = document.querySelector<HTMLElement>('.citation-preview')!;
      const bounds = document
        .querySelector<HTMLElement>('.pdf-host')!
        .getBoundingClientRect();
      const rect = card.getBoundingClientRect();
      return (
        rect.left >= bounds.left &&
        rect.right <= bounds.right &&
        rect.top >= bounds.top &&
        rect.bottom <= bounds.bottom
      );
    };
    await until(previewFits, 'preview clamped to resized reading area');
    check(
      true,
      'Citation preview uses current bounds after fit-width outline resizing',
    );
    document.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }),
    );
    outlineToggle.click();
    await until(fitsWidth, 'restore fit width after citation resize');
    await wait(400);
    hover(citation('1')!);
    await until(
      () => !!document.querySelector('.citation-preview'),
      'preview before scrolling under a still mouse',
    );
    // The test plays the mouse here, so the computer's own pointer stays out.
    const realMouse: string[] = [];
    const mouseEvents = ['pointerover', 'pointermove', 'pointerout'] as const;
    const holdBack = (event: PointerEvent) => {
      if (!event.isTrusted) return;
      event.stopImmediatePropagation();
      realMouse.push(`${event.type} ${event.clientX},${event.clientY}`);
    };
    for (const type of mouseEvents) addEventListener(type, holdBack, true);
    document.querySelector<HTMLElement>(
      '.pdf-scroller:not(.staged)',
    )!.scrollTop += 60;
    await until(
      () => !document.querySelector('.citation-preview'),
      'scrolling closes the preview',
    );
    // What the browser sends when a page scrolls another link under the mouse.
    citation('2')!.dispatchEvent(
      new PointerEvent('pointerover', {
        bubbles: true,
        pointerType: 'mouse',
        ...mouseAt,
      }),
    );
    await wait(700);
    check(
      !document.querySelector('.citation-preview'),
      'A citation scrolled under a still mouse opens no preview',
    );
    await progress(`Real mouse events held back: ${realMouse.join('; ')}`);
    citation('2')!.dispatchEvent(
      new PointerEvent('pointermove', {
        bubbles: true,
        pointerType: 'mouse',
        clientX: mouseAt.clientX + 1,
        clientY: mouseAt.clientY,
      }),
    );
    await until(
      () =>
        document
          .querySelector('.citation-preview')
          ?.getAttribute('aria-label') === 'Reference 2',
      'preview once the mouse moves',
    );
    check(true, 'Moving the mouse on that citation opens its preview');
    for (const type of mouseEvents) removeEventListener(type, holdBack, true);
    document.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }),
    );
    input('Zoom percent', '135');
    await wait(250);
    input('Page number', '5');
    await wait(700);
    const scroller = document.querySelector<HTMLDivElement>(
      '.pdf-scroller:not(.staged)',
    )!;
    const page = scroller.querySelector<HTMLElement>(
      '.page[data-page-number="5"]',
    )!;
    scroller.scrollTop =
      page.getBoundingClientRect().top -
      scroller.getBoundingClientRect().top +
      scroller.scrollTop +
      page.clientHeight * 0.42;
    scroller.dispatchEvent(new Event('scroll'));
    await wait(900);
    const before = (await state()).document!.view;
    check(
      before.page === 5 && Math.abs(Number(before.zoom) - 1.35) < 0.01,
      'Page 5 at 135% set and persisted',
    );
    await progress('Checking compact rebuild status');
    const readingHeight = document
      .querySelector('.pdf-host')!
      .getBoundingClientRect().height;
    const statusButton = () =>
      document.querySelector<HTMLButtonElement>(
        '[aria-label="Status details"]',
      )!;
    await invoke('test_step', { action: 'missing', report: null });
    await until(
      async () => (await state()).document?.status === 'waiting',
      'missing PDF waits for rebuild',
    );
    await until(
      () => statusButton().textContent?.includes('Waiting for PDF') ?? false,
      'inline waiting status',
    );
    check(
      statusButton().classList.contains('status-warning') &&
        !document.querySelector(
          '.recovery-panel, .update-badge, .error-banner',
        ) &&
        Math.abs(
          document.querySelector('.pdf-host')!.getBoundingClientRect().height -
            readingHeight,
        ) < 1,
      'Temporary rebuild conditions use an amber footer without resizing the preview',
    );
    statusButton().click();
    await until(
      () =>
        document
          .querySelector('#document-status-details')!
          .matches(':popover-open'),
      'status details popover',
    );
    check(
      document
        .querySelector('.status-detail-message')!
        .textContent!.includes('Local file is unavailable') &&
        Math.abs(
          document.querySelector('.pdf-host')!.getBoundingClientRect().height -
            readingHeight,
        ) < 1,
      'Full diagnostics are available on demand without changing reading-area height',
    );
    document
      .querySelector<HTMLButtonElement>('[popovertargetaction="hide"]')!
      .click();
    await until(
      () =>
        !document
          .querySelector('#document-status-details')!
          .matches(':popover-open'),
      'status details dismissed',
    );
    await progress('Replacing local fixture');
    await invoke('test_step', { action: 'replace', report: null });
    await until(async () => {
      const t = (await state()).document!;
      return (
        t.revision >= 2 && t.snapshot === t.confirmed && t.status === 'watching'
      );
    }, 'reload');
    await wait(900);
    const after = (await state()).document!.view;
    check(
      after.page === 5 &&
        Math.abs(Number(after.zoom) - 1.35) < 0.01 &&
        Math.abs(before.fraction - after.fraction) < 0.015,
      'Reload preserved page, zoom and in-page position',
    );
    check(
      (
        document.querySelector('.pdf-scroller:not(.staged)')?.textContent ?? ''
      ).includes('0002'),
      'Replacement text is revision 0002',
    );
    input('Page number', '1');
    await until(() => !!citation('1'), 'citation before invalid update');
    await wait(600);
    hover(citation('1')!);
    await until(
      () => !!document.querySelector('.citation-preview'),
      'hover preview before invalid update',
    );
    const oldCanvas = document.querySelector(
      '.pdf-scroller:not(.staged) canvas',
    );
    await progress('Rejecting partial update');
    await invoke('test_step', { action: 'invalid', report: null });
    await until(async () => {
      const t = (await state()).document!;
      return t.revision >= 3 && t.status === 'invalid';
    }, 'invalid revision rejected');
    await wait(400);
    check(
      statusButton().textContent!.includes('Waiting for valid PDF') &&
        statusButton().classList.contains('status-warning') &&
        !document.querySelector(
          '.error-banner, .recovery-panel, .update-badge',
        ) &&
        Math.abs(
          document.querySelector('.pdf-host')!.getBoundingClientRect().height -
            readingHeight,
        ) < 1,
      'An invalid replacement stays in the footer and retains a fixed reading area',
    );
    check(
      oldCanvas === document.querySelector('.pdf-scroller:not(.staged) canvas'),
      'Invalid update retained the original rendered canvas',
    );
    check(
      !!document.querySelector('.citation-preview'),
      'Invalid update retained the committed citation preview',
    );
    await progress('Checking CLI New window launch');
    await invoke('test_step', { action: 'launch', report: null });
    let child: {
      passed: boolean;
      process_id: number;
      window_label?: string;
    } | null = null;
    await until(async () => {
      child = await invoke('test_child_report');
      return !!child;
    }, 'second process report');
    check(
      !!child!.passed &&
        (plan.single_process_windows
          ? child!.process_id === plan.process_id &&
            child!.window_label !== plan.window_label
          : child!.process_id !== plan.process_id),
      plan.single_process_windows
        ? 'New window launch opened an isolated window in the running desktop process'
        : 'New window launch opened a separate desktop process and window',
    );
    check(
      (await state()).document?.id === id,
      'Second window left the original document unchanged',
    );
    check(
      (await state()).document?.annotation === null,
      'CLI annotation left the original window unmarked',
    );
    await invoke('test_step', { action: 'restore', report: null });
    await until(
      async () =>
        (await state()).document?.status === 'watching' &&
        !document.querySelector('.citation-preview'),
      'successful replacement closes the old preview',
    );
    await until(() => !!citation('1'), 'replacement citation classification');
    hover(citation('1')!);
    await until(
      () =>
        document
          .querySelector('.citation-text')
          ?.textContent?.includes('revision 0001') ?? false,
      'new-scene reference text',
    );
    check(
      !document
        .querySelector('.citation-text')!
        .textContent!.includes('revision 0002'),
      'Replacement discarded old reference extraction results',
    );
    await annotate(
      '--page',
      '3',
      '--rect',
      '10,20,30,40',
      '--message',
      'Selected PDF region',
    );
    await until(
      () => !!document.querySelector('.oryc-marked-page[data-page-number="3"]'),
      'CLI marked the PDF rectangle on page three',
    );
    await show('--page', '2');
    await until(
      () =>
        document.querySelector<HTMLInputElement>(
          'input[aria-label="Page number"]',
        )?.value === '2',
      'CLI navigated to PDF page two',
    );
    check(
      !!document.querySelector('.oryc-marked-page[data-page-number="3"]'),
      'Showing a PDF page preserves its existing annotation',
    );
    await annotate('--clear');
    await until(
      () => !document.querySelector('.oryc-marked-page'),
      'CLI cleared the PDF highlight',
    );
    check(true, 'CLI annotated and cleared a PDF region');
    const boxButton = Array.from(
      document.querySelectorAll<HTMLButtonElement>('.reader .toolbar button'),
    ).find((b) => b.textContent?.trim() === 'Box comment')!;
    boxButton.click();
    const pdfHost = document.querySelector<HTMLElement>('.pdf-host')!;
    const pdfPage1 = document.querySelector<HTMLElement>(
      '.pdf-scroller:not(.staged) .page[data-page-number="1"]',
    )!;
    const page1Bounds = pdfPage1.getBoundingClientRect();
    const prevPdfCapture = pdfHost.setPointerCapture;
    pdfHost.setPointerCapture = () => {};
    try {
      pdfPage1.dispatchEvent(
        new PointerEvent('pointerdown', {
          clientX: page1Bounds.left + page1Bounds.width * 0.2,
          clientY: page1Bounds.top + page1Bounds.height * 0.2,
          bubbles: true,
          cancelable: true,
          pointerId: 9,
          button: 0,
        }),
      );
      pdfHost.dispatchEvent(
        new PointerEvent('pointermove', {
          clientX: page1Bounds.left + page1Bounds.width * 0.55,
          clientY: page1Bounds.top + page1Bounds.height * 0.4,
          bubbles: true,
          cancelable: true,
          pointerId: 9,
          button: 0,
        }),
      );
      pdfHost.dispatchEvent(
        new PointerEvent('pointerup', {
          clientX: page1Bounds.left + page1Bounds.width * 0.55,
          clientY: page1Bounds.top + page1Bounds.height * 0.4,
          bubbles: true,
          cancelable: true,
          pointerId: 9,
          button: 0,
        }),
      );
    } finally {
      pdfHost.setPointerCapture = prevPdfCapture;
    }
    await until(
      () => !!document.querySelector('.comment-composer'),
      'PDF box comment composer',
    );
    await submitCommentComposer('Check PDF figure margin');
    await until(
      () =>
        !!document.querySelector(
          '.pdf-scroller:not(.staged) .page[data-page-number="1"] .pdf-comment-highlight',
        ) &&
        document.querySelector('.pdf-comment-badge')?.textContent?.trim() ===
          'c1',
      'PDF box comment highlight created quietly',
    );
    check(
      getComputedStyle(
        document.querySelector(
          '.pdf-scroller:not(.staged) .page[data-page-number="1"] .pdf-comment-highlight',
        )!,
      ).backgroundColor !== 'rgba(0, 0, 0, 0)',
      'PDF comment highlight has a visible fill',
    );
    check(
      !document.querySelector('.comments-panel'),
      'Posting a comment keeps the Comments sidebar closed by default',
    );
    window.dispatchEvent(
      new KeyboardEvent('keydown', {
        key: 'c',
        altKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    await until(
      () =>
        !!document.querySelector('.comments-panel [data-comment-card="c1"]'),
      'Alt+C opened Comments sidebar with thread card',
    );
    check(
      true,
      'PDF box-drag creates an overlay highlight and Alt+C opens the Comments sidebar',
    );
    Array.from(
      document.querySelectorAll<HTMLButtonElement>(
        '.comments-panel [data-comment-card="c1"] .comment-card-actions button',
      ),
    )
      .find((b) => b.textContent?.trim() === 'Delete')!
      .click();
    await until(
      () => !document.querySelector('[data-comment-card="c1"]'),
      'deleted PDF comment',
    );
    window.dispatchEvent(
      new KeyboardEvent('keydown', {
        key: 'c',
        altKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    await until(
      () => !document.querySelector('.comments-panel'),
      'Alt+C closed Comments sidebar',
    );
    // A quote is shown where its words are, whatever page it was saved with.
    for (const [quote, message] of [
      ['Page 4 of 6', 'Follow these words'],
      ['never printed', 'These words are gone'],
    ]) {
      await commentCommand(
        'add',
        '--page',
        '1',
        '--quote',
        quote!,
        '--message',
        message!,
      );
    }
    const toggleComments = () =>
      window.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'c', altKey: true, bubbles: true }),
      );
    toggleComments();
    const card = (message: string) =>
      Array.from(document.querySelectorAll<HTMLElement>('.comment-card')).find(
        (element) => element.textContent?.includes(message),
      );
    await until(
      () =>
        !!card('Follow these words')
          ?.querySelector('.comment-anchor-chip')
          ?.textContent?.includes('Page 4') &&
        card('These words are gone')?.querySelector('.comment-warning-tag')
          ?.textContent === 'Text not found',
      'PDF comment quotes located in the file',
    );
    card('Follow these words')!
      .querySelector<HTMLButtonElement>('.comment-card-jump')!
      .click();
    await until(
      () =>
        !!document.querySelector(
          '.pdf-scroller:not(.staged) .page[data-page-number="4"] .pdf-comment-highlight',
        ),
      'PDF comment highlighted on the page holding its words',
    );
    check(true, 'PDF comments follow their quoted words');
    // Picking a comment lets the next selection take it somewhere else.
    card('These words are gone')!
      .querySelector<HTMLButtonElement>('.comment-card-jump')!
      .click();
    const firstWords = () =>
      Array.from(
        document.querySelectorAll<HTMLElement>(
          '.pdf-scroller:not(.staged) .page[data-page-number="1"] .textLayer span',
        ),
      ).find((span) => span.textContent?.trim());
    await until(() => !!firstWords(), 'PDF text to move a comment to');
    const chosen = document.createRange();
    chosen.selectNodeContents(firstWords()!);
    window.getSelection()?.removeAllRanges();
    window.getSelection()?.addRange(chosen);
    document
      .querySelector('.pdf-host')!
      .dispatchEvent(new PointerEvent('pointerup', { bubbles: true }));
    await until(
      () => !!document.querySelector('.comment-selection-move'),
      'pill to move the picked PDF comment',
    );
    document
      .querySelector<HTMLButtonElement>('.comment-selection-move')!
      .click();
    await until(
      () =>
        card('These words are gone')
          ?.querySelector('.comment-moved-tag')
          ?.textContent?.trim() === 'Moved by you' &&
        !card('These words are gone')?.querySelector('.comment-warning-tag'),
      'moved PDF comment found at the selected words',
    );
    check(true, 'A picked PDF comment moves to the selected words');
    for (const commentId of Array.from(
      document.querySelectorAll<HTMLElement>('[data-comment-card]'),
      (element) => element.dataset.commentCard!,
    )) {
      await commentCommand('delete', '--comment', commentId);
    }
    await until(
      () => !document.querySelector('.comment-card'),
      'deleted PDF quote comments',
    );
    toggleComments();
    await until(
      () => !document.querySelector('.comments-panel'),
      'closed Comments sidebar after quote checks',
    );
    input('Page number', '5');
    await wait(900);
    await invoke('close_document', { id });
    check(
      !(await state()).document,
      'Closing document returned window to Home',
    );
    await invoke('test_step', { action: 'open_second', report: null });
    const focused = await invoke<string>('open_document', {
      target: { kind: 'local', path: `${plan.directory}/second.pdf` },
    });
    check(
      focused === '' && !(await state()).document,
      'Picking an already-open file from Home focuses it without opening a duplicate',
    );
    await invoke('test_step', { action: 'close_second', report: null });
    await invoke('open_document', { target: { kind: 'local', path: live } });
    await until(
      async () => !!(await state()).document?.confirmed,
      'recent reopen',
    );
    await wait(900);
    check(
      Number(
        document.querySelector<HTMLInputElement>(
          'input[aria-label="Page number"]',
        )?.value,
      ) === 5 &&
        Number(
          document.querySelector<HTMLInputElement>(
            'input[aria-label="Zoom percent"]',
          )?.value,
        ) === 135,
      'Reopening restored page and zoom from recents',
    );
    await progress('Checking internal reference highlights and navigation');
    input('Page number', '1');
    await until(
      () => !!citation('1') && !!citation('4'),
      'internal reference source page',
    );
    await wait(600);
    // Explicit section destinations and named figure/table destinations share
    // styling, but must retain ordinary navigation without bibliography previews.
    const internalReferences = () =>
      document.querySelectorAll<HTMLAnchorElement>(
        '.pdf-scroller:not(.staged) .page[data-page-number="1"] .linkAnnotation[data-internal-link] > a:not([data-citation-preview])',
      );
    check(
      internalReferences().length === 3,
      'Internal reference fixtures rendered',
    );
    const citationStyle = getComputedStyle(citation('1')!);
    const highlight = {
      background: citationStyle.backgroundColor,
      underline: citationStyle.boxShadow,
    };
    for (const [index, page] of [2, 3, 4].entries()) {
      const reference = internalReferences()[index]!;
      const style = getComputedStyle(reference);
      check(
        style.backgroundColor === highlight.background &&
          style.boxShadow === highlight.underline &&
          style.opacity === '1',
        'Section, figure, and table references share citation highlighting',
      );
      hover(reference);
      await wait(450);
      check(
        !document.querySelector('.citation-preview'),
        'Internal references do not open bibliography previews',
      );
      reference.click();
      await until(
        () =>
          document.querySelector<HTMLInputElement>(
            'input[aria-label="Page number"]',
          )!.value === String(page),
        'internal reference navigation',
      );
      check(true, 'Internal reference click reached its destination page');
      input('Page number', '1');
      await until(
        () => !!citation('1') && internalReferences().length === 3,
        'return from internal reference',
      );
      await wait(600);
    }
    await progress('Checking grouped citation ranges');
    await invoke('open_document', {
      target: { kind: 'local', path: `${plan.directory}/groups.pdf` },
    });
    const groupCitation = (label: string) =>
      [
        ...document.querySelectorAll<HTMLAnchorElement>(
          '.pdf-scroller:not(.staged) a[data-citation-group]',
        ),
      ].find((a) => a.dataset.citationGroup === label);
    await until(
      () =>
        !!groupCitation('1-8') &&
        !!groupCitation('1,4-6') &&
        !!groupCitation('7-9') &&
        document.querySelectorAll('a[data-citation-group="2-6"]').length === 2,
      'grouped citation classification',
    );
    await wait(600);
    const wrappedEndpoints = [
      ...document.querySelectorAll<HTMLAnchorElement>(
        'a[data-citation-group="2-6"]',
      ),
    ];
    check(
      wrappedEndpoints.length === 2,
      'Both wrapped range endpoints belong to the same group',
    );
    for (const endpoint of wrappedEndpoints) {
      hover(endpoint);
      await until(
        () =>
          document
            .querySelector('.citation-preview')
            ?.getAttribute('aria-label') === 'References 2-6',
        'wrapped range popover',
      );
      check(
        [...document.querySelectorAll<HTMLElement>('.citation-selector button')]
          .map((button) => button.textContent?.trim())
          .join(',') === '2,3,4,5,6',
        'Wrapped range popover shows every reference',
      );
      document.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }),
      );
      await wait(200);
    }
    const endpoints = [
      ...document.querySelectorAll<HTMLAnchorElement>(
        'a[data-citation-group="1-8"]',
      ),
    ];
    const leftEndpoint = endpoints[0].getBoundingClientRect(),
      rightEndpoint = endpoints.at(-1)!.getBoundingClientRect();
    const dashX = (leftEndpoint.right + rightEndpoint.left) / 2,
      dashY = (leftEndpoint.top + leftEndpoint.bottom) / 2;
    const dash = document.elementFromPoint(dashX, dashY)!;
    check(
      !dash.closest('.annotationLayer a'),
      'Range hover test targets the unlinked dash between endpoints',
    );
    dash.dispatchEvent(
      new PointerEvent('pointermove', {
        bubbles: true,
        pointerType: 'mouse',
        clientX: dashX,
        clientY: dashY,
      }),
    );
    await until(
      () =>
        document
          .querySelector('.citation-preview')
          ?.getAttribute('aria-label') === 'References 1-8',
      'hovering the range dash',
    );
    const displayedLabels = () =>
      [
        ...document.querySelectorAll<HTMLElement>(
          '.citation-preview .citation-selector button',
        ),
      ].map((e) => e.textContent?.trim());
    check(
      displayedLabels().join(',') === '1,2,3,4,5,6,7,8',
      'Range hover offers all eight references in its numbered selector',
    );
    const activeReference = () =>
      document.querySelector<HTMLElement>('.citation-preview .citation-entry')
        ?.dataset.referenceLabel;
    const position = () =>
      document.querySelector('.citation-position')?.textContent?.trim();
    const previousReference = () =>
      document.querySelector<HTMLButtonElement>(
        '[aria-label="Previous reference"]',
      )!;
    const nextReference = () =>
      document.querySelector<HTMLButtonElement>(
        '[aria-label="Next reference"]',
      )!;
    const chooseReference = (label: string) =>
      document
        .querySelector<HTMLButtonElement>(
          `.citation-selector button[aria-label="Show reference ${label}"]`,
        )!
        .click();
    check(
      activeReference() === '1' &&
        document.querySelectorAll('.citation-entry').length === 1 &&
        position() === '1 / 8',
      'A grouped preview shows one reference at a time with a position counter',
    );
    check(
      previousReference().disabled && !nextReference().disabled,
      'Previous navigation is disabled at the first reference',
    );
    nextReference().click();
    await until(
      () => activeReference() === '2' && position() === '2 / 8',
      'next reference in group',
    );
    check(
      document
        .querySelector(
          '.citation-entry[data-reference-label="2"] .citation-text',
        )!
        .textContent!.includes('Unique entry 2'),
      'The unlinked middle reference is extracted independently of surrounding body text',
    );
    previousReference().click();
    await until(() => activeReference() === '1', 'previous reference in group');
    chooseReference('8');
    await until(
      () => activeReference() === '8' && position() === '8 / 8',
      'numbered reference selection',
    );
    check(
      nextReference().disabled &&
        document.querySelector('.citation-selector button[aria-current="true"]')
          ?.textContent === '8',
      'The selected number is highlighted and next navigation stops at the last entry',
    );
    check(
      document.querySelectorAll('.citation-entry').length === 1,
      'Selecting an entry does not stack the other references below it',
    );
    chooseReference('2');
    await until(
      () => activeReference() === '2',
      'return to unlinked middle reference',
    );
    check(
      getComputedStyle(document.querySelector('.citation-preview')!)
        .fontSize ===
        getComputedStyle(document.querySelector('.toolbar button')!).fontSize,
      'Grouped preview keeps the toolbar font size',
    );
    const groupCard = document.querySelector<HTMLElement>('.citation-preview')!;
    groupCard.dispatchEvent(
      new PointerEvent('pointerenter', { pointerType: 'mouse' }),
    );
    const groupClipboardDescriptor = Object.getOwnPropertyDescriptor(
      navigator,
      'clipboard',
    );
    let groupedCopy = '';
    try {
      Object.defineProperty(navigator, 'clipboard', {
        configurable: true,
        value: {
          writeText: async (text: string) => {
            groupedCopy = text;
          },
        },
      });
      const middleEntry = document.querySelector(
        '.citation-entry[data-reference-label="2"]',
      )!;
      [...middleEntry.querySelectorAll<HTMLButtonElement>('button')]
        .find((b) => b.textContent?.startsWith('Copy '))!
        .click();
      await until(() => !!groupedCopy, 'copying an unlinked middle reference');
      check(
        groupedCopy.includes('Unique entry 2') &&
          !groupedCopy.includes('Unique entry 1'),
        'Each group copy action copies only its own entry',
      );
      [...middleEntry.querySelectorAll<HTMLButtonElement>('button')]
        .find((b) => b.textContent === 'Go to reference')!
        .click();
    } finally {
      if (groupClipboardDescriptor)
        Object.defineProperty(navigator, 'clipboard', groupClipboardDescriptor);
      else Reflect.deleteProperty(navigator, 'clipboard');
    }
    await until(
      () =>
        Number(
          document.querySelector<HTMLInputElement>(
            'input[aria-label="Page number"]',
          )!.value,
        ) === 5,
      'navigation to unlinked reference 2',
    );
    check(
      !document.querySelector('.citation-preview'),
      'An unlinked middle reference has working navigation to its bibliography page',
    );
    input('Page number', '1');
    await wait(600);
    hover(groupCitation('1,4-6')!);
    await until(
      () => displayedLabels().join(',') === '1,4,5,6',
      'mixed comma and range preview',
    );
    check(true, 'Mixed groups expand only their listed numbers');
    document
      .querySelector<HTMLButtonElement>(
        '.citation-selector button[aria-current="true"]',
      )!
      .dispatchEvent(
        new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }),
      );
    await until(
      () => activeReference() === '4' && position() === '2 / 4',
      'keyboard group navigation',
    );
    check(true, 'Arrow keys navigate the actual mixed-group order');
    document.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }),
    );
    hover(groupCitation('7-9')!);
    await until(
      () => displayedLabels().join(',') === '7,8,9',
      'partially unresolved group',
    );
    const boundaryCard =
      document.querySelector<HTMLElement>('.citation-preview')!;
    boundaryCard.dispatchEvent(
      new PointerEvent('pointerenter', { pointerType: 'mouse' }),
    );
    const headerTop = boundaryCard.getBoundingClientRect().top;
    const pagerBounds = nextReference().getBoundingClientRect();
    nextReference().focus();
    nextReference().click();
    await until(
      () => activeReference() === '8',
      'browse middle entry before boundary',
    );
    nextReference().focus();
    nextReference().click();
    await until(() => activeReference() === '9', 'select unresolved reference');
    await wait(350);
    check(
      !!document.querySelector('.citation-preview'),
      'Disabling the final Next button does not dismiss a hovered preview',
    );
    check(
      Math.abs(boundaryCard.getBoundingClientRect().top - headerTop) <= 1,
      'Changing reference length keeps the pager under the pointer',
    );
    const lastPagerBounds = nextReference().getBoundingClientRect();
    check(
      Math.abs(lastPagerBounds.left - pagerBounds.left) <= 1 &&
        Math.abs(lastPagerBounds.top - pagerBounds.top) <= 1,
      'The arrow stays in place when reference height or scrollbar visibility changes',
    );
    const scrollingContent =
      boundaryCard.querySelector<HTMLElement>('.citation-content')!;
    const longContent = document.createElement('div');
    longContent.style.height = '2000px';
    scrollingContent.append(longContent);
    try {
      await until(
        () => scrollingContent.scrollHeight > scrollingContent.clientHeight,
        'reference body overflow',
      );
      scrollingContent.scrollTop = 100;
      await wait(100);
      const scrolledPager = nextReference().getBoundingClientRect();
      check(
        Math.abs(scrolledPager.left - pagerBounds.left) <= 1 &&
          Math.abs(scrolledPager.top - pagerBounds.top) <= 1,
        'Body-only scrolling keeps the header and pager fixed without reserving header scrollbar space',
      );
    } finally {
      longContent.remove();
      scrollingContent.scrollTop = 0;
    }
    previousReference().focus();
    previousReference().click();
    await until(
      () => activeReference() === '8',
      'browse backward from last entry',
    );
    previousReference().focus();
    previousReference().click();
    await until(() => activeReference() === '7', 'browse back to first entry');
    await wait(250);
    check(
      !!document.querySelector('.citation-preview') &&
        previousReference().disabled,
      'Disabling the first Previous button also keeps a hovered preview open',
    );
    chooseReference('9');
    await until(
      () => activeReference() === '9',
      'return to unresolved reference',
    );
    const missingEntry = document.querySelector(
      '.citation-entry[data-reference-label="9"]',
    )!;
    check(
      missingEntry.textContent!.includes('could not be resolved') &&
        !missingEntry.querySelector('button'),
      'Missing references remain explicit and have no guessed navigation or copy action',
    );
    (document.activeElement as HTMLElement)?.blur();
    boundaryCard.dispatchEvent(
      new FocusEvent('focusout', { bubbles: true, relatedTarget: null }),
    );
    await wait(250);
    check(
      !!document.querySelector('.citation-preview'),
      'Loss of keyboard focus does not dismiss a card that still has the pointer',
    );
    boundaryCard.dispatchEvent(
      new PointerEvent('pointerleave', { pointerType: 'mouse' }),
    );
    await until(
      () => !document.querySelector('.citation-preview'),
      'dismiss after both pointer and keyboard leave the preview',
    );
    [
      ...document.querySelectorAll<HTMLAnchorElement>(
        'a[data-citation-group="1-8"]',
      ),
    ]
      .at(-1)!
      .click();
    await until(
      () =>
        Number(
          document.querySelector<HTMLInputElement>(
            'input[aria-label="Page number"]',
          )!.value,
        ) === 6,
      'native range endpoint navigation',
    );
    check(
      !document.querySelector('.citation-preview'),
      'Clicking a range endpoint preserves the PDF destination without pinning',
    );
    if (plan.fixture_port) {
      await progress('Testing the connect screen against the SFTP fixture');
      const screen = () => document.querySelector<HTMLElement>('.connection');
      const auth = () => document.querySelector<HTMLElement>('.auth-dialog');
      const button = (within: string, text: string) => {
        const found = [
          ...document.querySelectorAll<HTMLButtonElement>(`${within} button`),
        ].find((b) => b.textContent?.trim() === text);
        if (!found) throw new Error(`Missing button ${text}`);
        return found;
      };
      const type = (field: HTMLInputElement, value: string) => {
        field.value = value;
        field.dispatchEvent(new Event('input', { bubbles: true }));
      };
      const field = (label: string) => {
        const found = [...screen()!.querySelectorAll('label')]
          .find((l) => l.textContent?.trim().startsWith(label))
          ?.querySelector('input');
        if (!found) throw new Error(`Missing field ${label}`);
        return found;
      };
      const connect = () => screen()!.querySelector('form')!.requestSubmit();

      button('body', 'Open from SSH…').click();
      // The saved hosts load after the screen opens and would replace a typed one.
      await until(
        () =>
          !!screen()?.querySelector('.form-row') ||
          (screen()?.querySelectorAll('option').length ?? 0) > 1,
        'connect screen',
      );
      const profile = screen()!.querySelector('select')!;
      profile.value = 'custom';
      profile.dispatchEvent(new Event('change', { bubbles: true }));
      await until(
        () => !!screen()?.querySelector('.form-row'),
        'custom host fields',
      );
      type(field('Hostname'), '127.0.0.1');
      type(field('Username'), 'fixture');
      type(field('Port'), String(plan.fixture_port));

      connect();
      await until(() => !!auth(), 'unknown-host dialog');
      check(
        !!plan.fingerprint &&
          auth()!.textContent!.includes(plan.fingerprint.trim()),
        'Unknown-host dialog showed the fixture fingerprint',
      );
      button('.auth-dialog', 'Cancel').click();
      await until(
        () => !auth() && !!screen()?.querySelector('.inline-error'),
        'refused host key',
      );
      check(
        screen()!
          .querySelector('.inline-error')!
          .textContent!.includes('Connection cancelled'),
        'Cancelling the trust prompt says so on the connect screen',
      );

      connect();
      await until(() => !!auth(), 'unknown-host dialog again');
      button('.auth-dialog', 'Trust once').click();
      await until(() => !!auth()?.querySelector('input'), 'password prompt');
      const secret = auth()!.querySelector('input')!;
      check(secret.type === 'password', 'SSH secret prompt is masked');
      check(
        document.activeElement === secret,
        'SSH password input receives focus automatically',
      );
      type(secret, 'sshpdf-test-only');
      auth()!.querySelector('form')!.requestSubmit();

      const row = (name: string) =>
        [
          ...(screen()?.querySelectorAll<HTMLButtonElement>(
            '.file-list button',
          ) ?? []),
        ].find((b) => b.querySelector('span + span')?.textContent === name);
      await until(() => !!row('report.md'), 'remote folder listing');
      check(
        !!row('fixture.pdf') && !!row('docs') && !row('notes.txt'),
        'The connect screen lists folders and supported files over SFTP',
      );
      screen()!
        .querySelector<HTMLInputElement>('input[type="checkbox"]')!
        .click();
      await until(() => !!row('notes.txt'), 'all files');
      check(true, 'Show all files reveals the others');

      const address = () =>
        screen()!.querySelector<HTMLInputElement>('.path-bar input')!;
      const go = () =>
        screen()!.querySelector<HTMLFormElement>('.path-bar')!.requestSubmit();
      row('docs')!.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
      await until(
        () => !!row('next.md') && address().value === '/docs',
        'subfolder listing',
      );
      button('.connection .path-bar', '↑').click();
      await until(
        () => !!row('report.md') && address().value === '/',
        'parent folder listing',
      );
      check(true, 'A folder opens on double-click and the arrow goes back up');
      type(address(), '/missing');
      go();
      await until(
        () => !!screen()?.querySelector('.inline-error'),
        'missing folder error',
      );
      type(address(), '/');
      go();
      await until(
        () => !screen()?.querySelector('.inline-error') && !!row('report.md'),
        'listing after an error',
      );

      row('report.md')!.click();
      const openSelected = button('.connection footer', 'Open selected →');
      await until(() => !openSelected.disabled, 'selected file');
      openSelected.click();
      await until(async () => {
        const open = (await state()).document;
        return !screen() && !!open?.confirmed && open.target.kind === 'remote';
      }, 'browsed remote render');
      await until(
        () =>
          document.querySelector<HTMLImageElement>(
            '.markdown-preview img[alt="SSH image"]',
          )?.naturalWidth === 48,
        'SSH Markdown loaded its sibling image',
      );
      document
        .querySelector<HTMLAnchorElement>(
          '.markdown-preview a[data-oryc-link="./docs/next.md"]',
        )!
        .click();
      await until(
        () =>
          document.querySelector<HTMLImageElement>(
            '.markdown-preview img[alt="Parent image"]',
          )?.naturalWidth === 48,
        'SSH relative Markdown link and inherited root',
      );
      check(
        !(await state()).challenges.length,
        'SSH Markdown links and images reuse the authenticated source',
      );
    }
    if (plan.remote) {
      if (!plan.remote_host || !plan.remote_dir) {
        throw new Error('Remote E2E requires remote_host and remote_dir');
      }
      await progress('Opening real SSH fixture');
      await invoke<string>('open_document', {
        target: {
          kind: 'remote',
          host: plan.remote_host,
          path: `${plan.remote_dir}/fixture.pdf`,
        },
      });
      await until(
        async () => {
          const t = (await state()).document;
          return !!t?.confirmed && t.status === 'watching';
        },
        'real SSH render',
        90000,
      );
      check(
        document.querySelectorAll('.pdf-scroller:not(.staged) canvas').length >
          0,
        'Real Linux SSH/SFTP document rendered inside Windows app',
      );
      await invoke('update_settings', {
        settings: { ...(await state()).settings, verify_ms: 5000 },
      });
      input('Zoom percent', '135');
      await wait(250);
      input('Page number', '5');
      await wait(800);
      const remoteBefore = (await state()).document!.view;
      check(
        remoteBefore.page === 5,
        'Remote reading position reached page 5 before rebuilding',
      );
      await progress('Remote PDF ready for same-metadata rebuild');
      await until(
        async () => {
          const t = (await state()).document!;
          return (
            t.revision >= 2 &&
            t.snapshot === t.confirmed &&
            t.status === 'watching'
          );
        },
        'forced verification detected remote rebuild',
        45000,
      );
      await wait(700);
      const remoteAfter = (await state()).document!.view;
      check(
        remoteAfter.page === 5 &&
          Math.abs(Number(remoteAfter.zoom) - 1.35) < 0.01 &&
          Math.abs(remoteBefore.fraction - remoteAfter.fraction) < 0.015,
        'Remote forced verification refreshed same-size/same-mtime content and retained reading state',
      );
    }
    await progress('Checking image inspection');
    const imageTarget: Target = {
      kind: 'local',
      path: `${plan.directory}/live.png`,
    };
    for (const recent of (await state()).recents) {
      if (recent.name === 'live.png' && recent.target.kind === 'local')
        await invoke('remove_recent', { id: recent.id });
    }
    const imageId = await invoke<string>('open_document', {
      target: imageTarget,
    });
    const readout = () =>
      document.querySelector('.image-readout')?.textContent ?? '';
    await until(
      () =>
        document.querySelector<HTMLElement>('.image-surface')?.dataset
          .documentId === imageId && readout().includes('48 × 32 px'),
      'PNG displayed',
    );
    const surface = document.querySelector<HTMLDivElement>('.image-surface')!;
    const overlay = document.querySelector<HTMLDivElement>('.image-overlay')!;
    check(
      document.querySelector('.image-zoom')?.textContent === '100%' &&
        Math.abs(
          overlay.getBoundingClientRect().width * window.devicePixelRatio - 48,
        ) < 1 &&
        !document.querySelector('.image-inspector'),
      'New images open at 1:1 with the inspector closed',
    );
    const button = (label: string) =>
      Array.from(
        document.querySelectorAll<HTMLButtonElement>('.image-toolbar button'),
      ).find((button) => button.textContent?.trim() === label)!;
    button('Fit width').click();
    await until(
      () =>
        Math.abs(surface.clientWidth - overlay.getBoundingClientRect().width) <
        2,
      'Fit width fills the viewport',
    );
    const imagePrintButton = document.querySelector<HTMLButtonElement>(
      '.image-toolbar button[title^="Print image ("]',
    );
    check(
      Boolean(imagePrintButton && !imagePrintButton.disabled),
      'Image toolbar exposes an enabled Print action',
    );
    {
      const originalPrint = window.print;
      let printCalls = 0;
      window.print = () => {
        printCalls += 1;
      };
      try {
        imagePrintButton!.click();
        await until(() => printCalls === 1, 'Image print target prepared');
        const printTarget = document.querySelector<HTMLImageElement>(
          '.image-print-page img.image-print-target',
        );
        check(
          Boolean(
            printTarget &&
            printTarget.complete &&
            printTarget.naturalWidth === 48 &&
            printTarget.naturalHeight === 32,
          ),
          'Image Print mounts the full-resolution source image before invoking window.print()',
        );
        const printedImageBytes = await invoke<number>('test_export_pdf', {
          file: 'printed-image.pdf',
        });
        check(
          printedImageBytes > 1000,
          'Image print layout produces a valid PDF via WebView2 PrintToPdf',
        );
        window.dispatchEvent(new Event('afterprint'));
        await until(
          () => !document.querySelector('.image-print-target'),
          'Image print target cleaned up after printing',
        );
        check(
          true,
          'Image print revokes and cleans up its target on afterprint',
        );
      } finally {
        window.print = originalPrint;
        window.dispatchEvent(new Event('afterprint'));
      }
    }
    function atPixel(x: number, y: number) {
      const rect = overlay.getBoundingClientRect();
      return {
        clientX: rect.left + ((x + 0.5) / 48) * rect.width,
        clientY: rect.top + ((y + 0.5) / 32) * rect.height,
      };
    }
    function pointer(type: string, x: number, y: number, button = 0) {
      surface.dispatchEvent(
        new PointerEvent(type, {
          ...atPixel(x, y),
          bubbles: true,
          cancelable: true,
          pointerId: 5,
          button,
        }),
      );
    }
    const crosshairToggle = document.querySelector<HTMLButtonElement>(
      '.status-bar .footer-toggle',
    )!;
    if (crosshairToggle.getAttribute('aria-pressed') === 'false')
      crosshairToggle.click();
    // Moved again on each try: the app keeps only the last position of a frame,
    // so a real mouse event on the test machine can replace a single move.
    await until(() => {
      const sampled =
        readout().includes('2, 3') && readout().includes('#FF0000');
      if (!sampled) pointer('pointermove', 2, 3);
      return sampled;
    }, 'source pixel readout').catch((error: unknown) => {
      const box = (element: Element) =>
        JSON.stringify(element.getBoundingClientRect());
      throw new Error(
        `${String(error)}; readout ${readout()}; overlay ${box(overlay)} (attached ${overlay.isConnected}); surface ${box(surface)}`,
      );
    });
    check(
      !!document.querySelector('.image-guide.horizontal'),
      'Hover renders a crosshair and samples the source pixel',
    );
    const zoomBefore = overlay.getBoundingClientRect().width;
    surface.dispatchEvent(
      new WheelEvent('wheel', {
        ...atPixel(2, 3),
        ctrlKey: true,
        deltaY: -120,
        cancelable: true,
      }),
    );
    await until(
      () =>
        overlay.getBoundingClientRect().width > zoomBefore &&
        readout().includes('2, 3') &&
        readout().includes('#FF0000'),
      'zoom around sampled pixel',
    );
    check(true, 'Ctrl+wheel zoom preserves the sampled source position');
    pointer('pointerdown', 2, 3);
    pointer('pointerup', 2, 3);
    // Synthetic pointer events do not register an active native pointer.
    const capture = surface.setPointerCapture;
    surface.setPointerCapture = () => {};
    try {
      pointer('pointerdown', 2, 3, 2);
      pointer('pointermove', 8, 9, 2);
      pointer('pointerup', 8, 9, 2);
    } finally {
      surface.setPointerCapture = capture;
    }
    await until(() => readout().includes('7 × 7 px'), 'right-drag dimensions');
    check(
      true,
      'Right-drag reports pixel-snapped rectangle dimensions at custom zoom',
    );
    const contextMenuAt = (x: number, y: number) => {
      const prevCapture = surface.setPointerCapture;
      surface.setPointerCapture = () => {};
      try {
        pointer('pointerdown', x, y, 2);
        pointer('pointerup', x, y, 2);
      } finally {
        surface.setPointerCapture = prevCapture;
      }
      surface.dispatchEvent(
        new MouseEvent('contextmenu', {
          ...atPixel(x, y),
          bubbles: true,
          cancelable: true,
          button: 2,
        }),
      );
    };
    const menuLabels = () =>
      Array.from(
        document.querySelectorAll<HTMLButtonElement>(
          '.image-context-menu button',
        ),
      ).map((item) => item.textContent?.trim() ?? '');
    const imageClipboardDescriptor = Object.getOwnPropertyDescriptor(
      Navigator.prototype,
      'clipboard',
    );
    const copiedBlobs: Blob[] = [];
    let copiedSelectionText = '';
    try {
      Object.defineProperty(navigator, 'clipboard', {
        configurable: true,
        value: {
          writeText: async (value: string) => {
            copiedSelectionText = value;
          },
          write: async (items: ClipboardItem[]) => {
            for (const item of items) {
              copiedBlobs.push(await item.getType('image/png'));
            }
          },
        },
      });
      contextMenuAt(4, 5);
      await until(
        () => !!document.querySelector('.image-context-menu'),
        'selection context menu',
      );
      check(
        JSON.stringify(menuLabels()) ===
          JSON.stringify([
            'Copy selection as image',
            'Copy selection coordinates',
            'Add comment…',
            'Clear selection',
            'Copy image',
            'Copy pixel color',
          ]) && !!document.querySelector('.image-context-divider'),
        'Right-click with an active selection puts selection actions above the divider',
      );
      document
        .querySelectorAll<HTMLButtonElement>('.image-context-menu button')[0]!
        .click();
      await until(() => copiedBlobs.length === 1, 'copied cropped image');
      const croppedBitmap = await createImageBitmap(copiedBlobs[0]!);
      check(
        croppedBitmap.width === 7 && croppedBitmap.height === 7,
        'Copy selection as image writes a cropped PNG matching the selection',
      );
      croppedBitmap.close();

      contextMenuAt(4, 5);
      await until(
        () => !!document.querySelector('.image-context-menu'),
        'selection context menu for coordinates',
      );
      document
        .querySelectorAll<HTMLButtonElement>('.image-context-menu button')[1]!
        .click();
      await until(
        () => copiedSelectionText === '2, 3 · 7 × 7 px',
        'copied selection coordinates',
      );

      contextMenuAt(4, 5);
      await until(
        () => !!document.querySelector('.image-context-menu'),
        'selection context menu for clear',
      );
      document
        .querySelectorAll<HTMLButtonElement>('.image-context-menu button')[3]!
        .click();
      await until(
        () => !readout().includes('Selection'),
        'cleared selection from context menu',
      );

      contextMenuAt(4, 5);
      await until(
        () => !!document.querySelector('.image-context-menu'),
        'no-selection context menu',
      );
      check(
        JSON.stringify(menuLabels()) ===
          JSON.stringify(['Copy image', 'Copy pixel color']) &&
          !document.querySelector('.image-context-divider'),
        'Right-click without a selection shows only Copy image and Copy pixel color',
      );
      document
        .querySelectorAll<HTMLButtonElement>('.image-context-menu button')[0]!
        .click();
      await until(() => copiedBlobs.length === 2, 'copied full image');
      const fullBitmap = await createImageBitmap(copiedBlobs[1]!);
      check(
        fullBitmap.width === 48 && fullBitmap.height === 32,
        'Copy image writes the full image PNG to the clipboard',
      );
      fullBitmap.close();
    } finally {
      if (imageClipboardDescriptor)
        Object.defineProperty(navigator, 'clipboard', imageClipboardDescriptor);
      else Reflect.deleteProperty(navigator, 'clipboard');
    }
    button('Inspector').click();
    await until(
      () => !!document.querySelector('.image-inspector .image-history-row'),
      'sample history',
    );
    check(
      document
        .querySelector('.image-history-row')!
        .textContent!.includes('#FF0000'),
      'Pinned samples remain available in inspector history',
    );
    button('1:1').click();
    await until(
      () => document.querySelector('.image-zoom')?.textContent === '100%',
      'actual image size',
    );
    check(
      Math.abs(
        overlay.getBoundingClientRect().width * window.devicePixelRatio - 48,
      ) < 1,
      '1:1 uses one screen pixel per source pixel',
    );
    button('Fit width').click();
    const captureCommentDrag = surface.setPointerCapture;
    surface.setPointerCapture = () => {};
    try {
      pointer('pointerdown', 10, 12, 2);
      pointer('pointermove', 20, 22, 2);
      pointer('pointerup', 20, 22, 2);
    } finally {
      surface.setPointerCapture = captureCommentDrag;
    }
    await until(
      () => !!document.querySelector('.comment-selection-pill'),
      'image Add comment selection pill',
    );
    document
      .querySelector<HTMLButtonElement>('.comment-selection-pill')!
      .click();
    await until(
      () => !!document.querySelector('.comment-composer'),
      'image comment composer',
    );
    await submitCommentComposer('Tighten this chart crop');
    await until(
      () =>
        document.querySelector('.image-comment-badge')?.textContent?.trim() ===
          'c1' &&
        document
          .querySelector('.image-toolbar')
          ?.textContent?.includes('Comments (1)') === true,
      'image comment created and overlay shown',
    );
    check(
      !document.querySelector('.comments-panel'),
      'Image comment posting keeps Comments sidebar closed by default',
    );
    window.dispatchEvent(
      new KeyboardEvent('keydown', {
        key: 'c',
        altKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    await until(
      () =>
        !!document.querySelector('.comments-panel [data-comment-card="c1"]'),
      'Alt+C opened image Comments sidebar',
    );
    const originalImage = (await state()).document!.confirmed;
    await invoke('test_step', { action: 'image_invalid', report: null });
    await until(
      async () => (await state()).document?.status === 'invalid',
      'invalid image update',
    );
    pointer('pointermove', 2, 3);
    await until(
      () => readout().includes('#FF0000'),
      'last good image after invalid update',
    );
    check(
      (await state()).document?.confirmed === originalImage,
      'Invalid image rebuild retains the last good preview',
    );
    await until(
      () => statusButton().textContent!.includes('Waiting for valid image'),
      'the status calls an image an image',
    );
    await invoke('test_step', { action: 'image_restore', report: null });
    await until(
      () => statusButton().textContent!.includes('Watching'),
      'undoing a broken change clears its error',
    );
    await invoke('test_step', { action: 'image_replace', report: null });
    await until(async () => {
      const t = (await state()).document;
      return (
        !!t?.confirmed &&
        t.confirmed !== originalImage &&
        t.status === 'watching'
      );
    }, 'recovered image');
    await until(
      () =>
        !!document
          .querySelector('.image-inspector-heading')
          ?.textContent?.includes('48 × 32'),
      'image inspector after reload',
    );
    await until(() => {
      pointer('pointermove', 2, 3);
      return readout().includes('#0000FF');
    }, 'updated source color');
    check(true, 'Live reload replaces the decoded image and updates sampling');
    check(
      document
        .querySelector('[data-comment-card="c1"] .comment-body')
        ?.textContent?.includes('Tighten this chart crop') === true,
      'Open image comments persist across live file reloads',
    );
    {
      const card = () =>
        document.querySelector<HTMLElement>(
          '.comments-panel [data-comment-card="c1"]',
        );
      const cardButton = (label: string) =>
        Array.from(
          card()!.querySelectorAll<HTMLButtonElement>(
            '.comment-card-actions button',
          ),
        ).find((item) => item.textContent?.trim() === label)!;
      const tab = (label: string) =>
        Array.from(
          document.querySelectorAll<HTMLButtonElement>('.comments-tabs button'),
        ).find((item) => item.textContent?.includes(label))!;
      const replyField = () =>
        card()?.querySelector<HTMLTextAreaElement>(
          '.comment-reply-form textarea',
        );
      const empty = (message: string) =>
        document
          .querySelector('.comments-empty')
          ?.textContent?.includes(message) === true;

      card()!.querySelector<HTMLButtonElement>('.comment-card-jump')!.click();
      await until(
        () => card()!.classList.contains('selected'),
        'picked the comment in the panel',
      );
      cardButton('Reply').click();
      await until(() => !!replyField(), 'reply form opened');
      press('Escape', {}, replyField()!);
      await until(() => !replyField(), 'Escape closed the reply form');
      cardButton('Reply').click();
      await until(() => !!replyField(), 'reply form opened again');
      type(replyField()!, 'The left edge too');
      press('Enter', { ctrlKey: true }, replyField()!);
      await until(
        () =>
          !replyField() &&
          card()
            ?.querySelector('.comment-replies')
            ?.textContent?.includes('The left edge too') === true,
        'reply posted from the panel',
      );
      check(
        card()!
          .querySelector('.comment-reply .comment-author-tag')
          ?.textContent?.trim() === 'You',
        'A reply written in the panel is posted as the user',
      );

      await until(() => !cardButton('Resolve').disabled, 'reply finished');
      cardButton('Resolve').click();
      await until(
        () =>
          tab('Resolved').textContent!.includes('(1)') &&
          empty('No open comments.'),
        'comment resolved from the panel',
      );
      tab('Resolved').click();
      await until(() => !!card(), 'resolved comment listed');
      await until(() => !cardButton('Reopen').disabled, 'resolve finished');
      cardButton('Reopen').click();
      await until(
        () =>
          tab('Open').textContent!.includes('(1)') &&
          empty('No resolved comments.'),
        'comment reopened from the panel',
      );
      tab('Open').click();
      await until(() => !!card(), 'reopened comment listed');
      check(
        (await state()).document!.comments[0]?.status === 'open',
        'A comment can be resolved and reopened from the panel',
      );
    }
    await commentCommand(
      'reply',
      '--comment',
      'c1',
      '--message',
      'Cropped margins',
    );
    await commentCommand('resolve', '--comment', 'c1');
    await until(
      () =>
        document
          .querySelector('.comments-tabs')
          ?.textContent?.includes('Resolved (1)') === true,
      'CLI reply and resolve updated live comments panel',
    );
    Array.from(
      document.querySelectorAll<HTMLButtonElement>('.comments-tabs button'),
    )
      .find((b) => b.textContent?.includes('Resolved'))!
      .click();
    await until(
      () =>
        document
          .querySelector('[data-comment-card="c1"] .comment-replies')
          ?.textContent?.includes('Cropped margins') === true,
      'agent reply visible inside resolved thread',
    );
    check(
      true,
      'Agent reply and resolve via oryc comment sync live into the desktop UI',
    );
    Array.from(
      document.querySelectorAll<HTMLButtonElement>(
        '.comments-panel [data-comment-card="c1"] .comment-card-actions button',
      ),
    )
      .find((b) => b.textContent?.trim() === 'Delete')!
      .click();
    await until(
      () => !document.querySelector('[data-comment-card="c1"]'),
      'deleted image comment',
    );
    document
      .querySelector<HTMLButtonElement>('[aria-label="Close comments panel"]')!
      .click();
    {
      const imageWidth = () =>
        document.querySelector('.image-overlay')!.getBoundingClientRect().width;
      const fitted = imageWidth();
      press('-', { ctrlKey: true });
      await until(
        () => imageWidth() < fitted * 0.95,
        'Ctrl+- zoomed the image out',
      );
      press('=', { ctrlKey: true });
      await until(
        () => Math.abs(imageWidth() - fitted) < 2,
        'Ctrl+= zoomed the image back in',
      );
      button('Fit width').click();
      await annotate('--rect', '1,2,10,8');
      await until(
        () => !!document.querySelector('.image-annotation-region'),
        'image region marked',
      );
      press('Escape');
      await until(
        async () =>
          !document.querySelector('.image-annotation-region') &&
          (await state()).document?.annotation === null,
        'Escape dismissed the marked region',
      );
      check(true, 'Image zoom and highlights respond to the keyboard');
    }
    button('Fullscreen').click();
    await until(
      () => !!document.querySelector('.app.image-fullscreen'),
      'native image fullscreen',
    );
    check(
      !document.querySelector('.image-toolbar'),
      'Fullscreen gives the entire window to the image',
    );
    window.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'F11', cancelable: true }),
    );
    await until(
      () => !document.querySelector('.app.image-fullscreen'),
      'exit image fullscreen',
    );
    await until(
      async () => (await state()).document?.view.image?.mode === 'fit_width',
      'chosen zoom saved',
    );
    await invoke('close_document', { id: imageId });
    await invoke('open_document', { target: imageTarget });
    await until(
      async () => !!(await state()).document?.confirmed,
      'image reopened',
    );
    check(
      (await state()).document?.view.image?.mode === 'fit_width',
      'Reopening an image restores its saved zoom mode',
    );

    for (const recent of (await state()).recents) {
      if (recent.name === 'tall.png' && recent.target.kind === 'local')
        await invoke('remove_recent', { id: recent.id });
    }
    const tallId = await invoke<string>('open_document', {
      target: {
        kind: 'local',
        path: `${plan.directory}/tall.png`,
      } satisfies Target,
    });
    await until(
      async () =>
        document.querySelector<HTMLElement>('.image-surface')?.dataset
          .documentId === tallId &&
        readout().includes('8192 px') &&
        !!(await state()).document?.confirmed,
      'tall image displayed',
    );
    const tallSurface = document
      .querySelector('.image-surface')!
      .getBoundingClientRect();
    const fittedImage = document
      .querySelector('.image-overlay')!
      .getBoundingClientRect();
    check(
      button('Fit image').getAttribute('aria-pressed') === 'true' &&
        fittedImage.width <= tallSurface.width &&
        Math.abs(fittedImage.height - tallSurface.height) < 1,
      'An image that only overflows vertically opens fully visible in Fit image',
    );
    button('1:1').click();
    await show('--rect', '5,7000,20,40');
    await until(() => {
      const bounds = document
        .querySelector('.image-overlay')!
        .getBoundingClientRect();
      const regionCenter = bounds.top + bounds.height * (7020 / 8192);
      return (
        Math.abs(regionCenter - (tallSurface.top + tallSurface.height / 2)) < 4
      );
    }, 'CLI centered the image region');
    check(
      !document.querySelector('.image-annotation-region'),
      'Showing an image region adds no highlight',
    );

    await progress('Checking SVG drawings');
    {
      const open = async (name: string) => {
        const id = await invoke<string>('open_document', {
          target: {
            kind: 'local',
            path: `${plan.directory}/${name}`,
          } satisfies Target,
        });
        await until(
          async () =>
            document.querySelector<HTMLElement>('.image-surface')?.dataset
              .documentId === id &&
            readout().includes('60 × 40 px') &&
            (await state()).document?.status === 'watching',
          `${name} displayed at the size it gives itself`,
        );
      };
      const hoverAt = (x: number, y: number) => {
        const drawn = document
          .querySelector('.image-overlay')!
          .getBoundingClientRect();
        document.querySelector('.image-surface')!.dispatchEvent(
          new PointerEvent('pointermove', {
            clientX: drawn.left + ((x + 0.5) / 60) * drawn.width,
            clientY: drawn.top + ((y + 0.5) / 40) * drawn.height,
            bubbles: true,
          }),
        );
      };
      const reads = (x: number, y: number, color: string) =>
        until(() => {
          hoverAt(x, y);
          return readout().includes(`${x}, ${y}`) && readout().includes(color);
        }, `SVG color ${color} at ${x}, ${y}`);
      await open('drawing.svg');
      await reads(5, 5, '#FF0000');
      await reads(40, 20, '#FFFFFF');
      check(true, 'An SVG shows its colors, on white where it is transparent');
      button('Fit width').click();
      // The color on screen at a place between two whole pixels.
      const screen = (x: number) => {
        const canvas = document.querySelector<HTMLCanvasElement>(
          '.image-surface > canvas',
        )!;
        const drawn = document
          .querySelector('.image-overlay')!
          .getBoundingClientRect();
        const origin = canvas.getBoundingClientRect();
        const scale = window.devicePixelRatio;
        return Array.from(
          canvas
            .getContext('2d')!
            .getImageData(
              (drawn.left - origin.left + (x / 60) * drawn.width) * scale,
              (canvas.height / 2) | 0,
              1,
              1,
            ).data,
        ).join();
      };
      await until(
        () =>
          screen(20.25) === '255,0,0,255' &&
          screen(20.75) === '255,255,255,255',
        'a zoomed SVG is redrawn sharply',
      );
      check(true, 'Zooming in redraws an SVG instead of enlarging its pixels');
      const confirmed = (await state()).document!.confirmed;
      await invoke('test_step', { action: 'svg_partial', report: null });
      await until(
        async () => (await state()).document?.status === 'invalid',
        'half-written SVG rejected',
      );
      await reads(5, 5, '#FF0000');
      check(
        (await state()).document?.confirmed === confirmed,
        'A half-written SVG keeps the last good drawing',
      );
      await invoke('test_step', { action: 'svg_replace', report: null });
      await reads(5, 5, '#0000FF');
      await reads(40, 20, '#00FF00');
      check(
        true,
        'A changed SVG is redrawn, on its own background if it has one',
      );
      // WebKit does not let the page read colors from a drawing with HTML labels.
      await open('labels.svg');
      await until(() => {
        hoverAt(50, 30);
        return readout().includes('50, 30');
      }, 'position in an SVG with HTML labels');
      check(true, 'An SVG with HTML labels opens and reports positions');
    }

    await progress('Checking Mermaid files');
    {
      const open = (name: string) =>
        invoke<string>('open_document', {
          target: {
            kind: 'local',
            path: `${plan.directory}/${name}`,
          } satisfies Target,
        });
      const details = () =>
        document.querySelector('.status-detail-message')!.textContent!;
      const diagramId = await open('diagram.mmd');
      await until(
        async () =>
          document.querySelector<HTMLElement>('.image-surface')?.dataset
            .documentId === diagramId &&
          (await state()).document?.status === 'watching' &&
          /^\d+ × \d+ px/.test(readout().trim()),
        'Mermaid file drawn',
      );
      const size = readout().trim();
      await show('--rect', '5,5,20,20');
      check(true, 'A Mermaid file opens as a picture with its own positions');
      await invoke('test_step', { action: 'diagram_broken', report: null });
      await until(
        () => statusButton().textContent!.includes('Error on line 3'),
        'the status names the line with the mistake',
      );
      check(
        details().includes('Preview -> Comment') &&
          readout().trim() === size &&
          !document.querySelector('.image-empty'),
        'A mistake in a Mermaid file keeps the last good drawing',
      );
      await invoke('test_step', { action: 'diagram_restore', report: null });
      await until(
        () => statusButton().textContent!.includes('Watching'),
        'fixing the mistake clears the error',
      );
      await open('broken.mmd');
      await until(
        () =>
          document
            .querySelector('.image-empty')
            ?.textContent?.includes('Source -> Preview') === true,
        'a Mermaid file that starts out broken shows its mistake',
      );
      check(true, 'Mermaid mistakes are shown, and clear once fixed');
    }

    await progress('Checking Markdown preview');
    const markdownTarget: Target = {
      kind: 'local',
      path: `${plan.directory}/docs/report.md`,
    };
    for (const recent of (await state()).recents) {
      if (recent.name === 'report.md' && recent.target.kind === 'local')
        await invoke('remove_recent', { id: recent.id });
    }
    const markdownId = await invoke<string>('open_document', {
      target: markdownTarget,
    });
    const preview = () =>
      document.querySelector<HTMLElement>('.markdown-preview');
    const inline = (alt: string) =>
      preview()?.querySelector<HTMLImageElement>(`img[alt="${alt}"]`);
    await until(
      () =>
        inline('Sibling image')?.naturalWidth === 48 &&
        inline('Drawing')?.naturalWidth === 60 &&
        (preview()?.querySelector<HTMLImageElement>('.markdown-diagram')
          ?.naturalWidth ?? 0) > 0 &&
        !!preview()?.querySelector('.markdown-diagram-error'),
      'Markdown preview, image, and Pele diagram',
    );
    const codeBlocks = Array.from(
      preview()!.querySelectorAll<HTMLElement>('.markdown-code'),
    );
    const codeLabels = codeBlocks.map((block) =>
      block.querySelector('.markdown-code-lang')?.textContent?.trim(),
    );
    const jsKeyword =
      codeBlocks[0]?.querySelector<HTMLElement>('.hljs-keyword');
    const jsNumber = codeBlocks[0]?.querySelector<HTMLElement>('.hljs-number');
    const cmakeKeyword =
      codeBlocks[1]?.querySelector<HTMLElement>('.hljs-keyword');
    check(
      !!preview()?.querySelector('table') &&
        codeLabels[0] === 'js' &&
        codeLabels[1] === 'cmake' &&
        !!jsKeyword &&
        !!jsNumber &&
        !!cmakeKeyword &&
        getComputedStyle(jsKeyword).color !== getComputedStyle(jsNumber).color,
      'Markdown preview renders tables, language labels, extra languages, and multi-color syntax highlighting',
    );
    {
      const clipboardDescriptor = Object.getOwnPropertyDescriptor(
        navigator,
        'clipboard',
      );
      let copiedCode = '';
      try {
        Object.defineProperty(navigator, 'clipboard', {
          configurable: true,
          value: {
            writeText: async (text: string) => {
              copiedCode = text;
            },
          },
        });
        codeBlocks[0]!
          .querySelector<HTMLButtonElement>('button[data-oryc-copy]')!
          .click();
        await until(
          () =>
            copiedCode ===
            'const result = 42;\nconst resultCount = result + 1;\n',
          'Copy code copied only the code content without language label',
        );
      } finally {
        if (clipboardDescriptor)
          Object.defineProperty(navigator, 'clipboard', clipboardDescriptor);
        else Reflect.deleteProperty(navigator, 'clipboard');
      }
    }
    {
      const selectButton = codeBlocks[0]!.querySelector<HTMLButtonElement>(
        'button[data-oryc-select]',
      )!;
      selectButton.click();
      await until(
        () =>
          selectButton.getAttribute('aria-pressed') === 'true' &&
          codeBlocks[0]!.dataset.orycSelectMode === '1',
        'Code block Select mode enabled',
      );
      const codeEl = codeBlocks[0]!.querySelector<HTMLElement>('code')!;
      const walker = document.createTreeWalker(codeEl, NodeFilter.SHOW_TEXT);
      let tokenNode: Text | undefined;
      let tokenOffset = -1;
      let current: Node | null;
      while ((current = walker.nextNode())) {
        const idx = (current.textContent ?? '').indexOf('result');
        if (idx !== -1) {
          tokenNode = current as Text;
          tokenOffset = idx;
          break;
        }
      }
      if (!tokenNode) throw new Error('Missing result token in JS code block');
      const tokenRange = document.createRange();
      tokenRange.setStart(tokenNode, tokenOffset);
      tokenRange.setEnd(tokenNode, tokenOffset + 'result'.length);
      const sel = window.getSelection();
      sel?.removeAllRanges();
      sel?.addRange(tokenRange);
      document.dispatchEvent(new Event('selectionchange'));
      preview()!.dispatchEvent(
        new PointerEvent('pointerup', { bubbles: true }),
      );
      const supportsHighlights =
        typeof CSS !== 'undefined' &&
        'highlights' in CSS &&
        typeof Highlight !== 'undefined';
      await until(
        () =>
          selectButton.textContent?.trim() === 'Select (2)' &&
          (!supportsHighlights ||
            CSS.highlights.get('oryc-code-match')?.size === 1),
        'Code block Select mode highlighted whole-word repeat without matching resultCount',
      );
      await wait(80);
      check(
        !document.querySelector('.comment-selection-pill'),
        'Code block Select mode suppresses the Add comment pill inside the active block',
      );
      selectButton.dispatchEvent(
        new PointerEvent('pointerup', { bubbles: true }),
      );
      selectButton.click();
      await until(
        () =>
          selectButton.getAttribute('aria-pressed') === 'false' &&
          selectButton.textContent?.trim() === 'Select' &&
          (!supportsHighlights || !CSS.highlights.has('oryc-code-match')) &&
          window.getSelection()?.isCollapsed !== false,
        'Toggling Select off cleared the selection and highlights',
      );
      await wait(80);
      check(
        !document.querySelector('.comment-selection-pill'),
        'Toggling Select off clears the selection without showing the Add comment pill',
      );
      selectButton.click();
      await until(
        () => selectButton.getAttribute('aria-pressed') === 'true',
        'Re-enabled Select mode for Escape check',
      );
      sel?.removeAllRanges();
      sel?.addRange(tokenRange);
      document.dispatchEvent(new Event('selectionchange'));
      await until(
        () =>
          selectButton.textContent?.trim() === 'Select (2)' &&
          (!supportsHighlights ||
            CSS.highlights.get('oryc-code-match')?.size === 1),
        'Highlighted repeat before Escape',
      );
      window.dispatchEvent(
        new KeyboardEvent('keydown', {
          key: 'Escape',
          bubbles: true,
          cancelable: true,
        }),
      );
      await until(
        () =>
          selectButton.getAttribute('aria-pressed') === 'false' &&
          selectButton.textContent?.trim() === 'Select' &&
          (!supportsHighlights || !CSS.highlights.has('oryc-code-match')) &&
          window.getSelection()?.isCollapsed !== false,
        'Escape exited code block Select mode and cleared selection and highlights',
      );
      check(
        true,
        'Code block Select button toggles whole-word occurrence highlighting cleanly',
      );
    }
    check(
      !!preview()?.querySelector('img.markdown-diagram[src^="blob:"]') &&
        !!preview()?.querySelector('pre[data-oryc-diagram]'),
      'Pele renders valid diagrams and leaves the source visible for failed ones',
    );
    await until(
      () =>
        !!inline('Parent image')?.title.includes('outside the Markdown root'),
      'parent image blocked by default',
    );
    check(
      !inline('Network image')?.hasAttribute('src') &&
        !preview()?.querySelector('#unsafe-markup') &&
        !!preview()?.textContent?.includes('<img id="unsafe-markup"'),
      'Markdown keeps raw HTML inert and skips network images',
    );
    const expandButton = inline('Sibling image')
      ?.closest('.markdown-media')
      ?.querySelector<HTMLButtonElement>('button[data-oryc-expand]');
    check(!!expandButton, 'Loaded Markdown image has an expand button');
    expandButton!.click();
    await until(
      () =>
        (document.querySelector<HTMLImageElement>('.markdown-lightbox img')
          ?.naturalWidth ?? 0) === 48,
      'Markdown image lightbox opened',
    );
    const lightboxImage = document.querySelector<HTMLImageElement>(
      '.markdown-lightbox img',
    )!;
    const expandedRect = lightboxImage.getBoundingClientRect();
    check(
      expandedRect.width > 48 &&
        document
          .querySelector('.markdown-lightbox')
          ?.textContent?.includes('48 × 32 px') === true,
      'Markdown image lightbox enlarges the image in Fit mode',
    );
    const lightboxZoom = () =>
      document.querySelector('.markdown-lightbox-zoom')?.textContent ?? '';
    const fittedZoom = lightboxZoom();
    for (const [key, zoom] of [
      ['1', '100%'],
      ['+', '125%'],
      ['-', '100%'],
      ['0', fittedZoom],
    ] as const) {
      press(key);
      await until(() => lightboxZoom() === zoom, `${key} zoomed to ${zoom}`);
    }
    for (const zoom of ['100%', fittedZoom]) {
      document
        .querySelector('.markdown-lightbox-frame')!
        .dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
      await until(
        () => lightboxZoom() === zoom,
        `double-click zoomed to ${zoom}`,
      );
    }
    check(
      fittedZoom !== '100%',
      'Keys and double-click switch a Markdown image between its sizes',
    );
    document
      .querySelector<HTMLButtonElement>(
        '.markdown-lightbox button[title^="Toggle fullscreen ("]',
      )!
      .click();
    await until(
      () => !!document.querySelector('.app.image-fullscreen'),
      'Markdown lightbox fullscreen enabled',
    );
    window.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }),
    );
    await until(
      () =>
        !document.querySelector('.markdown-lightbox') &&
        !document.querySelector('.app.image-fullscreen'),
      'Escape closes Markdown lightbox and exits fullscreen',
    );
    check(
      true,
      'Markdown image lightbox supports fullscreen and closes cleanly on Escape',
    );
    await until(
      () =>
        preview()!.querySelectorAll<HTMLImageElement>('img.markdown-diagram')
          .length === 2,
      'both Mermaid diagrams rendered',
    );
    const diagrams = Array.from(
      preview()!.querySelectorAll<HTMLImageElement>('img.markdown-diagram'),
    );
    for (const diagram of diagrams) {
      diagram.click();
      await until(
        () =>
          (document.querySelector<HTMLImageElement>(
            '.markdown-lightbox-frame.diagram img',
          )?.naturalWidth ?? 0) > 0,
        'Mermaid diagram opened in lightbox',
      );
      const diagramImg = document.querySelector<HTMLImageElement>(
        '.markdown-lightbox-frame.diagram img',
      )!;
      const beforeZoom = diagramImg.getBoundingClientRect().width;
      document
        .querySelector<HTMLButtonElement>(
          '.markdown-lightbox button[aria-label="Zoom in"]',
        )!
        .click();
      await until(
        () => diagramImg.getBoundingClientRect().width > beforeZoom,
        'Mermaid diagram zoomed in lightbox',
      );
      document
        .querySelector<HTMLButtonElement>(
          '.markdown-lightbox button[aria-label="Close expanded image"]',
        )!
        .click();
      await until(
        () => !document.querySelector('.markdown-lightbox'),
        'Mermaid diagram lightbox closed',
      );
    }
    check(
      true,
      'Multiple Mermaid diagrams expand and zoom cleanly in the Markdown lightbox',
    );
    {
      diagrams[1]!.click();
      await until(
        () =>
          (document.querySelector<HTMLImageElement>(
            '.markdown-lightbox-frame.diagram img',
          )?.naturalWidth ?? 0) > 0,
        'diagram opened for panning',
      );
      const stage = document.querySelector<HTMLElement>(
        '.markdown-lightbox-stage',
      )!;
      const bounds = stage.getBoundingClientRect();
      const center = {
        bubbles: true,
        cancelable: true,
        clientX: bounds.left + bounds.width / 2,
        clientY: bounds.top + bounds.height / 2,
      };
      for (let step = 0; step < 20; step++)
        stage.dispatchEvent(
          new WheelEvent('wheel', { ...center, deltaY: -120 }),
        );
      await until(
        () => lightboxZoom() === '800%' && stage.classList.contains('pannable'),
        'wheel zoomed the diagram past the window',
      );
      const left = () =>
        stage.querySelector('img')!.getBoundingClientRect().left;
      const startLeft = left();
      // Synthetic pointer events do not register an active native pointer.
      stage.setPointerCapture = () => {};
      const drag = { ...center, pointerId: 1, button: 0 };
      stage
        .querySelector('.markdown-lightbox-frame')!
        .dispatchEvent(new PointerEvent('pointerdown', drag));
      const moved = { ...drag, clientX: drag.clientX - 80 };
      stage.dispatchEvent(new PointerEvent('pointermove', moved));
      stage.dispatchEvent(new PointerEvent('pointerup', moved));
      await until(
        () => Math.abs(left() - (startLeft - 80)) < 2,
        'dragging moved the diagram',
      );
      // The click that ends a drag must not count as one beside the diagram.
      stage.dispatchEvent(new MouseEvent('click', center));
      await wait(100);
      check(
        !!document.querySelector('.markdown-lightbox'),
        'Dragging a zoomed diagram moves it and keeps it open',
      );
      stage.dispatchEvent(new MouseEvent('click', center));
      await until(
        () => !document.querySelector('.markdown-lightbox'),
        'click beside the diagram closed it',
      );
    }
    const mdButton = (label: string) =>
      Array.from(
        document.querySelectorAll<HTMLButtonElement>(
          '.markdown-viewer .toolbar button',
        ),
      ).find((el) => el.textContent?.trim() === label)!;
    const standardWidth = preview()!.getBoundingClientRect().width;
    check(
      mdButton('Standard').getAttribute('aria-pressed') === 'true' &&
        mdButton('Wide').getAttribute('aria-pressed') === 'false',
      'Markdown opens in Standard reading width by default',
    );
    mdButton('Wide').click();
    await until(
      () =>
        mdButton('Wide').getAttribute('aria-pressed') === 'true' &&
        preview()!.getBoundingClientRect().width > standardWidth + 20,
      'Markdown switched to Wide reading width',
    );
    await until(
      async () => (await state()).document?.view.markdown?.wide === true,
      'Wide reading width persisted in Markdown view state',
    );
    mdButton('Standard').click();
    await until(
      () =>
        mdButton('Standard').getAttribute('aria-pressed') === 'true' &&
        Math.abs(preview()!.getBoundingClientRect().width - standardWidth) < 2,
      'Markdown restored Standard reading width',
    );
    check(
      true,
      'Markdown Standard and Wide reading widths toggle and persist cleanly',
    );
    const mdZoomReset = document.querySelector<HTMLButtonElement>(
      '.markdown-viewer .toolbar button.markdown-zoom',
    )!;
    const mdZoomIn = document.querySelector<HTMLButtonElement>(
      '.markdown-viewer .toolbar button[aria-label="Zoom in"]',
    )!;
    const mdScroll = document.querySelector<HTMLElement>('.markdown-scroll')!;
    const mdFontSize = () => parseFloat(getComputedStyle(preview()!).fontSize);
    check(
      mdZoomReset.textContent?.trim() === '100%' &&
        Math.abs(mdFontSize() - 15) < 0.2,
      'Markdown opens at 100% zoom by default',
    );
    mdZoomIn.click();
    await until(
      () => mdZoomReset.textContent?.trim() === '110%' && mdFontSize() > 16,
      'Markdown Zoom in button increased font size',
    );
    window.dispatchEvent(
      new KeyboardEvent('keydown', {
        key: '=',
        ctrlKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    await until(
      async () =>
        mdZoomReset.textContent?.trim() === '120%' &&
        (await state()).document?.view.markdown?.zoom === 1.2,
      'Ctrl+= zoomed Markdown to 120% and persisted per document',
    );
    const zoomBeforeWheel = parseInt(mdZoomReset.textContent ?? '100', 10);
    mdScroll.dispatchEvent(
      new WheelEvent('wheel', {
        deltaY: -120,
        ctrlKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    await until(
      () => parseInt(mdZoomReset.textContent ?? '100', 10) > zoomBeforeWheel,
      'Ctrl+wheel zoomed Markdown in',
    );
    const zoomAfterWheel = parseInt(mdZoomReset.textContent ?? '100', 10);
    press('-', { ctrlKey: true });
    await until(
      () => parseInt(mdZoomReset.textContent ?? '100', 10) < zoomAfterWheel,
      'Ctrl+- zoomed Markdown out',
    );
    window.dispatchEvent(
      new KeyboardEvent('keydown', {
        key: '0',
        ctrlKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    await until(
      async () =>
        mdZoomReset.textContent?.trim() === '100%' &&
        Math.abs(mdFontSize() - 15) < 0.2 &&
        (await state()).document?.view.markdown?.zoom === 1,
      'Ctrl+0 reset Markdown zoom to 100%',
    );
    check(
      true,
      'Markdown zoom works via toolbar buttons, Ctrl+/-, Ctrl+0, and Ctrl+wheel, and persists per document',
    );
    const mdOutlineButton = document.querySelector<HTMLButtonElement>(
      '.markdown-viewer .toolbar button[title^="Document outline ("]',
    )!;
    mdOutlineButton.click();
    await until(
      () =>
        Array.from(
          document.querySelectorAll<HTMLButtonElement>(
            '.markdown-viewer .outline-items button',
          ),
        ).some((el) => el.textContent?.trim() === 'Local report'),
      'Markdown outline lists document headings',
    );
    document
      .querySelector<HTMLButtonElement>(
        '.markdown-viewer .outline-items button',
      )!
      .click();
    window.dispatchEvent(
      new KeyboardEvent('keydown', {
        key: 'b',
        ctrlKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    await until(
      () => !document.querySelector('.markdown-viewer .outline'),
      'Ctrl+B closed Markdown outline',
    );
    check(
      true,
      'Markdown outline toggles (including Ctrl+B) and navigates headings',
    );
    window.dispatchEvent(
      new KeyboardEvent('keydown', {
        key: 'f',
        ctrlKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    await until(
      () => !!document.querySelector('.markdown-viewer #find-input'),
      'Ctrl+F opened Markdown find bar',
    );
    const mdFindInput = document.querySelector<HTMLInputElement>(
      '.markdown-viewer #find-input',
    )!;
    mdFindInput.value = 'report';
    mdFindInput.dispatchEvent(new Event('input', { bubbles: true }));
    await until(
      () =>
        document
          .querySelector('.markdown-viewer .find-count')
          ?.textContent?.trim() === '1 / 2',
      'Markdown find matched both occurrences',
    );
    document
      .querySelector<HTMLButtonElement>(
        '.markdown-viewer .find-bar button[type="submit"]',
      )!
      .click();
    await until(
      () =>
        document
          .querySelector('.markdown-viewer .find-count')
          ?.textContent?.trim() === '2 / 2',
      'Markdown find Next advanced to second match',
    );
    press('Enter', { shiftKey: true }, mdFindInput);
    await until(
      () =>
        document
          .querySelector('.markdown-viewer .find-count')
          ?.textContent?.trim() === '1 / 2',
      'Shift+Enter returned to the first match',
    );
    window.dispatchEvent(
      new KeyboardEvent('keydown', {
        key: 'Escape',
        bubbles: true,
        cancelable: true,
      }),
    );
    await until(
      () => !document.querySelector('.markdown-viewer .find-bar'),
      'Escape closed Markdown find bar',
    );
    check(true, 'Markdown find highlights, counts, and steps through matches');
    const mdExportButton = mdButton('Export PDF');
    const mdPrintButton = mdButton('Print');
    check(
      Boolean(
        mdExportButton &&
        !mdExportButton.disabled &&
        mdPrintButton &&
        !mdPrintButton.disabled,
      ),
      'Markdown toolbar exposes enabled Export PDF and Print actions',
    );
    {
      const originalPrint = window.print;
      let printCalls = 0;
      window.print = () => {
        printCalls += 1;
      };
      try {
        press('p', { ctrlKey: true });
        await until(() => printCalls === 1, 'Ctrl+P printed the Markdown');
      } finally {
        window.print = originalPrint;
      }
    }
    const exportedPdfBytes = await invoke<number>('test_export_pdf', {
      file: 'exported-markdown.pdf',
    });
    check(
      exportedPdfBytes > 1000,
      'Markdown Export PDF produces a valid PDF via WebView2 PrintToPdf',
    );
    await annotate(
      '--heading',
      'Local report',
      '--message',
      'Selected Markdown heading',
    );
    await until(
      () =>
        preview()?.querySelector('.oryc-marked-heading')?.textContent ===
        'Local report',
      'CLI marked the Markdown heading',
    );
    await annotate('--clear');
    await until(
      () => !preview()?.querySelector('.oryc-marked-heading'),
      'CLI cleared the Markdown highlight',
    );
    check(true, 'CLI annotated and cleared a Markdown heading');
    check(
      !preview()?.querySelector('.oryc-heading-comment-btn'),
      'Markdown headings do not render hovering Comment buttons',
    );
    await commentCommand(
      'add',
      '--heading',
      'Local report',
      '--message',
      'Expand summary heading',
    );
    await until(
      () =>
        !!preview()?.querySelector(
          'h1.oryc-comment-heading [data-comment-badge="c1"]',
        ) && preview()?.querySelector('h1')?.textContent === 'Local report',
      'Markdown CLI heading comment badge and preserved heading text',
    );
    const headingNode = preview()?.querySelector('h1')?.firstChild;
    if (!headingNode) throw new Error('Missing Markdown heading text');
    // On a Wayland desktop, WebKitGTK sometimes collapses a selection right after
    // a script makes it. Select again then, but only then: a selection that stays
    // must bring up the button.
    const selectForComment = (node: Node, message: string) =>
      until(() => {
        if (document.querySelector('.comment-selection-pill')) return true;
        const selection = window.getSelection()!;
        if (selection.isCollapsed) {
          const range = document.createRange();
          range.selectNodeContents(node);
          selection.removeAllRanges();
          selection.addRange(range);
          preview()!.dispatchEvent(
            new PointerEvent('pointerup', { bubbles: true }),
          );
        }
        return false;
      }, message);
    await selectForComment(
      headingNode,
      'Markdown heading selection Add comment pill',
    );
    document
      .querySelector<HTMLButtonElement>('.comment-selection-pill')!
      .click();
    await until(
      () => !!document.querySelector('.comment-composer'),
      'Markdown heading selection comment composer',
    );
    await submitCommentComposer('Tighten title');
    await until(
      () =>
        preview()?.querySelector(
          'h1 mark.oryc-comment-quote[data-comment-id="c2"]',
        )?.textContent === 'Local report',
      'Markdown heading selection quote highlight mark',
    );
    check(
      !document.querySelector('.comments-panel'),
      'Markdown comment posting keeps Comments sidebar closed by default',
    );
    const cellNode = preview()?.querySelector('td')?.firstChild;
    if (!cellNode) throw new Error('Missing Markdown table cell text');
    await selectForComment(cellNode, 'Markdown Add comment selection pill');
    document
      .querySelector<HTMLButtonElement>('.comment-selection-pill')!
      .click();
    await until(
      () => !!document.querySelector('.comment-composer'),
      'Markdown quote comment composer',
    );
    await submitCommentComposer('Verify PNG status');
    await until(
      () =>
        preview()?.querySelector(
          'mark.oryc-comment-quote[data-comment-id="c3"]',
        )?.textContent === 'PNG',
      'Markdown quote highlight mark',
    );
    await commentCommand('add', '--quote', 'Ready', '--message', 'Since when');
    await until(
      () =>
        preview()?.querySelector(
          'mark.oryc-comment-quote[data-comment-id="c4"]',
        )?.textContent === 'Ready',
      'Markdown CLI quote comment below a heading, given no heading',
    );
    check(
      !document.querySelector('.comments-panel'),
      'Markdown quote comment posting also keeps Comments sidebar closed',
    );
    window.dispatchEvent(
      new KeyboardEvent('keydown', {
        key: 'c',
        altKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    await until(
      () =>
        !!document.querySelector('.comments-panel [data-comment-card="c3"]'),
      'Alt+C opened Markdown Comments sidebar',
    );
    check(
      true,
      'Markdown heading selection, CLI heading comments, and quote comments highlight cleanly without altering heading text',
    );
    for (const commentId of ['c1', 'c2', 'c3', 'c4']) {
      await commentCommand('delete', '--comment', commentId);
    }
    await until(
      () =>
        !preview()?.querySelector('mark.oryc-comment-quote') &&
        !preview()?.querySelector('.oryc-comment-heading'),
      'cleared Markdown comments',
    );
    document
      .querySelector<HTMLButtonElement>('[aria-label="Close comments panel"]')!
      .click();
    const same = await invoke<string>('open_document', {
      target: markdownTarget,
      root: plan.directory,
    });
    await until(
      () => inline('Parent image')?.naturalWidth === 48,
      'parent image with explicit root',
    );
    check(
      same === markdownId,
      'An explicit root resolves sibling assets without reopening the document',
    );
    const markdownButton = (label: string) =>
      Array.from(
        document.querySelectorAll<HTMLButtonElement>(
          '.markdown-viewer .toolbar button',
        ),
      ).find((button) => button.textContent?.trim() === label)!;
    markdownButton('Source').click();
    await until(
      () =>
        document
          .querySelector('.markdown-source')
          ?.textContent?.includes('```mermaid') === true,
      'original Markdown source',
    );
    await show('--heading', 'Local report');
    await until(
      () => preview()?.querySelector('h1')?.textContent === 'Local report',
      'CLI located the Markdown heading in Preview mode',
    );
    check(
      !preview()?.querySelector('.oryc-marked-heading'),
      'Showing a Markdown heading adds no highlight',
    );
    markdownButton('Source').click();
    await invoke('test_step', { action: 'markdown_replace', report: null });
    await until(
      () =>
        document
          .querySelector('.markdown-source')
          ?.textContent?.includes('# Updated report') === true,
      'live Markdown update while showing source',
    );
    check(true, 'Markdown reload preserves Source mode');
    markdownButton('Preview').click();
    await until(
      () => preview()?.querySelector('h1')?.textContent === 'Updated report',
      'updated Markdown preview',
    );
    preview()!
      .querySelector<HTMLAnchorElement>('a[data-oryc-link="./next.md"]')!
      .click();
    await until(
      () =>
        preview()?.querySelector('h1')?.textContent === 'Next report' &&
        inline('Parent image')?.naturalWidth === 48,
      'linked Markdown and inherited root',
    );
    check(
      !!(await state()).document?.asset_root,
      'Relative Markdown links open in Oryc with the same asset root',
    );

    await progress('Checking home recent-file icons');
    await invoke('close_document', { id: (await state()).document!.id });
    const recentIcon = (name: string) =>
      Array.from(document.querySelectorAll('.recent-open'))
        .find((row) => row.querySelector('strong')?.textContent === name)
        ?.querySelector<HTMLImageElement>('img.recent-icon');
    const recentFiles = [
      ['live.pdf', 'pdf'],
      ['live.png', 'image'],
      ['next.md', 'markdown'],
    ];
    await until(
      () =>
        recentFiles.every(([name, icon]) => {
          const image = recentIcon(name);
          return (
            !!image?.naturalWidth &&
            new URL(image.src).pathname.includes(`/assets/${icon}-`)
          );
        }),
      'PDF, image, and Markdown recent icons',
    );
    check(true, 'Home recents render the shared file-type icons');

    await progress('Checking home and settings');
    {
      const recent = (name: string) =>
        Array.from(document.querySelectorAll('.recent-row')).find(
          (row) => row.querySelector('strong')?.textContent === name,
        );
      recent('live.pdf')!
        .querySelector<HTMLButtonElement>('.recent-open')!
        .click();
      await until(async () => {
        const current = (await state()).document;
        return (
          !!current?.confirmed &&
          current.target.path.endsWith('live.pdf') &&
          !!document.querySelector('.reader')
        );
      }, 'recent file opened');
      press('w', { ctrlKey: true });
      await until(
        async () =>
          !!document.querySelector('.home') && !(await state()).document,
        'Ctrl+W went back home',
      );
      check(true, 'A recent file opens from home, and Ctrl+W goes back');
      // Opened once, unlike files that the connect screen also opened over SSH.
      await until(() => !!recent('tall.png'), 'recents shown again');
      recent('tall.png')!
        .querySelector<HTMLButtonElement>('.recent-remove')!
        .click();
      await until(() => !recent('tall.png'), 'recent file removed');
      check(!!recent('live.pdf'), 'Removing a recent file leaves the others');

      const dialog = () =>
        document
          .querySelector('#settings-title')
          ?.closest<HTMLElement>('.dialog');
      const openSettings = async () => {
        Array.from(
          document.querySelectorAll<HTMLButtonElement>('.menu-list button'),
        )
          .find((item) => item.textContent?.trim() === 'Settings')!
          .click();
        await until(() => !!dialog(), 'settings opened');
      };
      const choose = (theme: string, size: string) => {
        const select = dialog()!.querySelector('select')!;
        select.value = theme;
        select.dispatchEvent(new Event('change', { bubbles: true }));
        type(
          dialog()!.querySelector<HTMLInputElement>('input[max="2048"]')!,
          size,
        );
      };
      const saved = (await state()).settings;
      const background = () =>
        getComputedStyle(document.querySelector('.app')!).backgroundColor;
      const darkBackground = background();

      await openSettings();
      choose('light', '300');
      press('Escape');
      await until(() => !dialog(), 'Escape closed settings');
      check(
        JSON.stringify((await state()).settings) === JSON.stringify(saved),
        'Leaving settings with Escape changes nothing',
      );

      await openSettings();
      choose('light', '300');
      dialog()!.querySelector('form')!.requestSubmit();
      await until(
        () =>
          !dialog() &&
          !!document.querySelector('.app.light') &&
          background() !== darkBackground,
        'light theme applied',
      );
      const changed = (await state()).settings;
      check(
        changed.theme === 'light' && changed.max_mb === 300,
        'Saved settings are kept and recolor the window',
      );

      await openSettings();
      choose(saved.theme, String(saved.max_mb));
      dialog()!.querySelector('form')!.requestSubmit();
      await until(
        () => !dialog() && !document.querySelector('.app.light'),
        'dark theme restored',
      );
      check(
        JSON.stringify((await state()).settings) === JSON.stringify(saved),
        'Settings can be changed back',
      );
    }

    await invoke('test_step', {
      action: 'report',
      report: JSON.stringify({ passed: true, results, before, after }, null, 2),
    });
    await progress('PASS');
  } catch (error) {
    await invoke('test_step', {
      action: 'report',
      report: JSON.stringify(
        {
          passed: false,
          results,
          error: String(error),
          ui: document.body.innerText,
          stage:
            document.querySelector<HTMLElement>('.pdf-host')?.dataset.stage,
          state: await state(),
        },
        null,
        2,
      ),
    });
  }
}
