// Minimal standards polyfills for older macOS WKWebView versions (macOS 12–14.3).
const promiseCtor = Promise as PromiseConstructor & {
  withResolvers?: <T>() => {
    promise: Promise<T>;
    resolve: (value: T | PromiseLike<T>) => void;
    reject: (reason?: unknown) => void;
  };
};

if (typeof promiseCtor.withResolvers !== 'function') {
  promiseCtor.withResolvers = function withResolvers<T>() {
    let resolve!: (value: T | PromiseLike<T>) => void;
    let reject!: (reason?: unknown) => void;
    const promise = new Promise<T>((res, rej) => {
      resolve = res;
      reject = rej;
    });
    return { promise, resolve, reject };
  };
}

if (
  typeof AbortSignal !== 'undefined' &&
  typeof AbortSignal.any !== 'function'
) {
  AbortSignal.any = function any(signals: AbortSignal[]): AbortSignal {
    const controller = new AbortController();
    for (const signal of signals) {
      if (signal.aborted) {
        controller.abort(signal.reason);
        return controller.signal;
      }
    }
    const listeners: Array<() => void> = [];
    const cleanup = () => {
      for (const remove of listeners) remove();
      listeners.length = 0;
    };
    for (const signal of signals) {
      const onAbort = () => {
        cleanup();
        controller.abort(signal.reason);
      };
      signal.addEventListener('abort', onAbort, { once: true });
      listeners.push(() => signal.removeEventListener('abort', onAbort));
    }
    return controller.signal;
  };
}

const arrayProto = Array.prototype as unknown as Record<string, unknown>;

if (typeof arrayProto.toSorted !== 'function') {
  Object.defineProperty(Array.prototype, 'toSorted', {
    value: function toSorted<T>(
      this: T[],
      compareFn?: (a: T, b: T) => number,
    ): T[] {
      return [...this].sort(compareFn);
    },
    configurable: true,
    writable: true,
  });
}

if (typeof arrayProto.toReversed !== 'function') {
  Object.defineProperty(Array.prototype, 'toReversed', {
    value: function toReversed<T>(this: T[]): T[] {
      return [...this].reverse();
    },
    configurable: true,
    writable: true,
  });
}

if (typeof arrayProto.toSpliced !== 'function') {
  Object.defineProperty(Array.prototype, 'toSpliced', {
    value: function toSpliced<T>(
      this: T[],
      start: number,
      deleteCount?: number,
      ...items: T[]
    ): T[] {
      const copy = [...this];
      if (deleteCount === undefined) copy.splice(start);
      else copy.splice(start, deleteCount, ...items);
      return copy;
    },
    configurable: true,
    writable: true,
  });
}

if (typeof arrayProto.with !== 'function') {
  Object.defineProperty(Array.prototype, 'with', {
    value: function arrayWith<T>(this: T[], index: number, value: T): T[] {
      const copy = [...this];
      const normalized = index < 0 ? copy.length + index : index;
      if (normalized < 0 || normalized >= copy.length) {
        throw new RangeError('Invalid index');
      }
      copy[normalized] = value;
      return copy;
    },
    configurable: true,
    writable: true,
  });
}

const transferArrayBuffer = function transfer(
  this: ArrayBuffer,
  newByteLength?: number,
): ArrayBuffer {
  const target =
    newByteLength === undefined
      ? this.byteLength
      : Math.max(0, Math.trunc(Number(newByteLength)));
  const out = new ArrayBuffer(target);
  const copyLen = Math.min(this.byteLength, target);
  if (copyLen > 0) {
    new Uint8Array(out, 0, copyLen).set(new Uint8Array(this, 0, copyLen));
  }
  return out;
};

const arrayBufferProto = ArrayBuffer.prototype as unknown as Record<
  string,
  unknown
>;

if (typeof arrayBufferProto.transfer !== 'function') {
  Object.defineProperty(ArrayBuffer.prototype, 'transfer', {
    value: transferArrayBuffer,
    configurable: true,
    writable: true,
  });
}

if (typeof arrayBufferProto.transferToFixedLength !== 'function') {
  Object.defineProperty(ArrayBuffer.prototype, 'transferToFixedLength', {
    value: transferArrayBuffer,
    configurable: true,
    writable: true,
  });
}

if (
  typeof Response !== 'undefined' &&
  typeof Response.prototype.bytes !== 'function'
) {
  Object.defineProperty(Response.prototype, 'bytes', {
    value: async function bytes(this: Response): Promise<Uint8Array> {
      return new Uint8Array(await this.arrayBuffer());
    },
    configurable: true,
    writable: true,
  });
}

if (typeof Blob !== 'undefined' && typeof Blob.prototype.bytes !== 'function') {
  Object.defineProperty(Blob.prototype, 'bytes', {
    value: async function bytes(this: Blob): Promise<Uint8Array> {
      return new Uint8Array(await this.arrayBuffer());
    },
    configurable: true,
    writable: true,
  });
}

if (
  typeof HTMLFormElement !== 'undefined' &&
  typeof HTMLFormElement.prototype.requestSubmit !== 'function'
) {
  HTMLFormElement.prototype.requestSubmit = function requestSubmit(
    this: HTMLFormElement,
    submitter?: HTMLElement | null,
  ) {
    if (submitter) {
      submitter.click();
      return;
    }
    const event = new Event('submit', { bubbles: true, cancelable: true });
    if (this.dispatchEvent(event)) this.submit();
  };
}

// Minimal HTML Popover API polyfill for macOS 12-13 WKWebView (pre-Safari 17).
// Its styles live in app.css: Tauri adds a nonce to style-src, so the CSP blocks
// any <style> element created at runtime.
if (
  typeof HTMLElement !== 'undefined' &&
  typeof document !== 'undefined' &&
  !('popover' in HTMLElement.prototype)
) {
  const OPEN_ATTR = 'data-popover-open';

  const emitToggle = (
    el: HTMLElement,
    type: 'beforetoggle' | 'toggle',
    oldState: 'open' | 'closed',
    newState: 'open' | 'closed',
  ) => {
    const event = new Event(type);
    Object.defineProperties(event, {
      oldState: { value: oldState },
      newState: { value: newState },
    });
    el.dispatchEvent(event);
  };

  const closeAutoPopovers = (except?: HTMLElement) => {
    for (const open of document.querySelectorAll<HTMLElement>(
      `[popover][${OPEN_ATTR}]`,
    )) {
      if (open === except) continue;
      const mode = open.getAttribute('popover');
      if (mode === '' || mode === 'auto') open.hidePopover();
    }
  };

  Object.defineProperty(HTMLElement.prototype, 'showPopover', {
    value: function showPopover(this: HTMLElement) {
      if (this.hasAttribute(OPEN_ATTR)) return;
      const mode = this.getAttribute('popover');
      if (mode === '' || mode === 'auto') closeAutoPopovers(this);
      emitToggle(this, 'beforetoggle', 'closed', 'open');
      this.setAttribute(OPEN_ATTR, '');
      emitToggle(this, 'toggle', 'closed', 'open');
    },
    configurable: true,
    writable: true,
  });

  Object.defineProperty(HTMLElement.prototype, 'hidePopover', {
    value: function hidePopover(this: HTMLElement) {
      if (!this.hasAttribute(OPEN_ATTR)) return;
      emitToggle(this, 'beforetoggle', 'open', 'closed');
      this.removeAttribute(OPEN_ATTR);
      emitToggle(this, 'toggle', 'open', 'closed');
    },
    configurable: true,
    writable: true,
  });

  Object.defineProperty(HTMLElement.prototype, 'togglePopover', {
    value: function togglePopover(this: HTMLElement, force?: boolean): boolean {
      const open = this.hasAttribute(OPEN_ATTR);
      const next = force === undefined ? !open : Boolean(force);
      if (next) this.showPopover();
      else this.hidePopover();
      return this.hasAttribute(OPEN_ATTR);
    },
    configurable: true,
    writable: true,
  });

  const nativeMatches = Element.prototype.matches;
  Element.prototype.matches = function matches(
    this: Element,
    selector: string,
  ): boolean {
    if (selector.trim() === ':popover-open') {
      return this.hasAttribute(OPEN_ATTR);
    }
    return nativeMatches.call(this, selector);
  };

  document.addEventListener('click', (event) => {
    const target = event.target instanceof Element ? event.target : null;
    const invoker = target?.closest<HTMLElement>('[popovertarget]');
    if (invoker) {
      const id = invoker.getAttribute('popovertarget');
      const popover = id ? document.getElementById(id) : null;
      if (popover && popover.hasAttribute('popover')) {
        const action = invoker.getAttribute('popovertargetaction') ?? 'toggle';
        if (action === 'hide') popover.hidePopover();
        else if (action === 'show') popover.showPopover();
        else popover.togglePopover();
        return;
      }
    }
    for (const open of document.querySelectorAll<HTMLElement>(
      `[popover][${OPEN_ATTR}]`,
    )) {
      const mode = open.getAttribute('popover');
      if (
        (mode === '' || mode === 'auto') &&
        (!target || !open.contains(target))
      ) {
        open.hidePopover();
      }
    }
  });

  document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') closeAutoPopovers();
  });
}
