<script lang="ts" module>
  import { getContext, setContext } from 'svelte';

  export type AppActions = {
    home: () => void;
    openFile: () => void;
    openRemote: () => void;
    openSettings: () => void;
    /** True briefly after the open document gets a new revision. */
    readonly updated: boolean;
  };

  const key = Symbol('app-actions');
  export function provideAppActions(actions: AppActions) {
    setContext(key, actions);
  }
</script>

<script lang="ts">
  import Mark from '../brand/Mark.svelte';
  import Menu from './Menu.svelte';
  import { modBadge } from '../../lib/platform';

  const actions = getContext<AppActions>(key);
</script>

<Menu triggerClass="app-menu-trigger" label="Oryc menu" title="Oryc menu">
  {#snippet trigger()}<Mark height={20} lit={actions.updated} />{/snippet}
  <button type="button" onclick={actions.home}>Home</button>
  <button type="button" data-key={modBadge('O')} onclick={actions.openFile}
    >Open file…</button
  >
  <button type="button" onclick={actions.openRemote}>Open from SSH…</button>
  <div class="menu-divider" role="separator"></div>
  <button type="button" onclick={actions.openSettings}>Settings</button>
</Menu>
