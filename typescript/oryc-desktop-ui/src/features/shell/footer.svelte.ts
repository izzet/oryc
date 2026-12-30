import { getContext, setContext, type Snippet } from 'svelte';

// The open viewer puts its readout and tool toggles in the status bar, which
// App renders outside of it.
const key = Symbol('footer');

export class Footer {
  content = $state.raw<Snippet>();
}

export function provideFooter() {
  return setContext(key, new Footer());
}

export function useFooter(content: Snippet) {
  const footer = getContext<Footer>(key);
  $effect(() => {
    footer.content = content;
    return () => {
      if (footer.content === content) footer.content = undefined;
    };
  });
}
