/**
 * Chooses the backend exactly once. Inside the Tauri runtime only the real
 * adapter is possible; outside it we refuse to quietly pretend, so the panel
 * falls back to the labelled fixture adapter instead of faking a real search.
 */

import type { Backend } from './backend';
import { createFixtureBackend } from './fixtureBackend';
import { isTauriRuntime, tauriBackend } from './tauriBackend';

let resolved: Backend | null = null;

export function resolveBackend(): Backend {
  if (resolved) return resolved;
  if (isTauriRuntime()) {
    resolved = tauriBackend;
  } else {
    resolved = createFixtureBackend();
  }
  return resolved;
}

/** Test seam. */
export function setBackendForTesting(backend: Backend | null): void {
  resolved = backend;
}