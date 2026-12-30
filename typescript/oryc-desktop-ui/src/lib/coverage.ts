import { invoke } from '@tauri-apps/api/core';

/** In a build instrumented for the GUI tests, keeps this window's counters on disk. */
export function keepCoverage() {
  // The instrumented modules create this as they load.
  const counters = () => (globalThis as { __coverage__?: object }).__coverage__;
  if (!counters()) return;
  let saved = '';
  setInterval(() => {
    const data = JSON.stringify(counters());
    if (data === saved) return;
    saved = data;
    void invoke('test_save_coverage', { data }).catch(() => {});
  }, 1000);
}
