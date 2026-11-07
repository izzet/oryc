import { invoke } from '@tauri-apps/api/core';
import type { State, Target } from './types';
export interface Plan {
  directory: string;
  remote: boolean;
  child: boolean;
  process_id: number;
  fixture_port: number | null;
  fingerprint: string | null;
}
export async function verify(plan: Plan) {
  const results: string[] = [];
  const wait = (ms: number) =>
    new Promise((resolve) => setTimeout(resolve, ms));
  const state = () => invoke<State>('state');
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
          .endsWith('second.pdf'),
        'Child preview opened requested PDF',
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
    const fitWidth = Array.from(document.querySelectorAll('button')).find(
      (button) => button.textContent?.trim() === 'Fit width',
    )!;
    fitWidth.click();
    const readingArea = document.querySelector<HTMLDivElement>(
      '.pdf-scroller:not(.staged)',
    )!;
    const firstPage = readingArea.querySelector<HTMLElement>('.page')!;
    const nextPage = firstPage.nextElementSibling as HTMLElement;
    const fitsWidth = () =>
      Math.abs(
        firstPage.getBoundingClientRect().width - readingArea.clientWidth,
      ) <= 2 && readingArea.scrollWidth <= readingArea.clientWidth + 1;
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
      'button[title="Document outline"]',
    )!;
    const fullWidth = firstPage.getBoundingClientRect().width;
    outlineToggle.click();
    await until(
      () =>
        fitsWidth() &&
        firstPage.getBoundingClientRect().width < fullWidth - 100,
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
    const oldCanvas = document.querySelector(
      '.pdf-scroller:not(.staged) canvas',
    );
    await progress('Rejecting partial update');
    await invoke('test_step', { action: 'invalid', report: null });
    await until(async () => {
      const t = (await state()).document!;
      return t.revision >= 3 && t.status === 'error';
    }, 'invalid revision rejected');
    await wait(400);
    check(
      oldCanvas === document.querySelector('.pdf-scroller:not(.staged) canvas'),
      'Invalid update retained the original rendered canvas',
    );
    await progress('Checking independent CLI window');
    await invoke('test_step', { action: 'launch', report: null });
    let child: { passed: boolean; process_id: number } | null = null;
    await until(async () => {
      child = await invoke('test_child_report');
      return !!child;
    }, 'second process report');
    check(
      !!child!.passed && child!.process_id !== plan.process_id,
      'CLI invocation opened a separate desktop process and window',
    );
    check(
      (await state()).document?.id === id,
      'Second window left the original document unchanged',
    );
    await invoke('test_step', { action: 'restore', report: null });
    await invoke('close_document', { id });
    check(
      !(await state()).document,
      'Closing document returned window to Home',
    );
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
    if (plan.fixture_port) {
      await progress(
        'Testing SSH trust, masked password prompt and SFTP browser',
      );
      const owner = crypto.randomUUID();
      let complete = false;
      let browserError = '';
      const connected = invoke<{ id: string; path: string }>(
        'connect_browser',
        {
          id: owner,
          target: {
            kind: 'remote',
            host: '127.0.0.1',
            user: 'fixture',
            port: plan.fixture_port,
            path: '/',
          },
        },
      ).then(
        (value) => {
          complete = true;
          return value;
        },
        (error) => {
          browserError = String(error);
          complete = true;
          throw error;
        },
      );
      for (let step = 0; step < 6 && !complete; step++) {
        await until(
          async () =>
            complete ||
            (await state()).challenges.some((c) => c.owner === owner),
          'fixture authentication challenge',
        );
        if (complete) break;
        const challenge = (await state()).challenges.find(
          (c) => c.owner === owner,
        )!;
        await until(
          () => !!document.querySelector('.auth-dialog'),
          'authentication dialog',
        );
        if (challenge.kind === 'trust') {
          check(
            !!plan.fingerprint &&
              challenge.detail.includes(plan.fingerprint.trim()),
            'Unknown-host dialog showed independently obtained fixture fingerprint',
          );
          const trust = [
            ...document.querySelectorAll<HTMLButtonElement>(
              '.auth-dialog button',
            ),
          ].find((b) => b.textContent === 'Trust once');
          if (!trust) throw new Error('Missing Trust once button');
          trust.click();
        } else {
          const field =
            document.querySelector<HTMLInputElement>('.auth-dialog input');
          check(field?.type === 'password', 'SSH secret prompt is masked');
          field!.value = 'sshpdf-test-only';
          field!.dispatchEvent(new Event('input', { bubbles: true }));
          (
            document.querySelector('.auth-dialog form') as HTMLFormElement
          ).requestSubmit();
        }
        await until(
          async () =>
            !(await state()).challenges.some((c) => c.id === challenge.id),
          'challenge response',
        );
      }
      const browser = await connected;
      const entries = await invoke<
        { name: string; path: string; directory: boolean }[]
      >('list_directory', { id: browser.id, path: '/' });
      check(
        entries.some((e) => e.name === 'fixture.pdf' && !e.directory),
        'Authenticated browser listed remote PDF over SFTP',
      );
      await invoke('open_browsed', { id: browser.id, path: '/fixture.pdf' });
      await until(
        async () => !!(await state()).document?.confirmed,
        'browsed remote render',
      );
      check(
        !browserError,
        'Browser handed its authenticated session to the reader',
      );
    }
    if (plan.remote) {
      await progress('Opening real SSH fixture');
      await invoke<string>('open_document', {
        target: {
          kind: 'remote',
          host: 'iit-ares',
          path: '/home/iyildirim/projects/sshpdf/fixture.pdf',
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
