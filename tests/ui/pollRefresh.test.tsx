import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { App } from '../../src/App';
import { createFixtureBackend, DEFAULT_SETTINGS } from '../../src/lib/fixtureBackend';
import { setBackendForTesting } from '../../src/lib/backendRuntime';
import type { Backend } from '../../src/lib/backend';
import type { AppState, SearchRequest, SearchResponse } from '../../src/lib/types';

/**
 * Liveness of the index poll.
 *
 * The panel polls `getState` while something is moving. F3 stopped that poll
 * from re-issuing a search on every progress tick, which was correct, but it
 * also left the panel with nothing that reacts when the index actually
 * *finishes* or the models become ready. A result set that was empty or lexical
 * only at the start of a long first index then stays that way forever, with the
 * query unchanged and no error anywhere.
 *
 * These tests drive the real component through the real hook against a
 * controlled backend whose `getState` moves under a timer. That reproduces the
 * React behaviour; it is not a claim about the native indexer.
 */

const FOLDERS = [
  { id: 'f-pics', path: '/Users/me/Pictures', fileCount: 2, status: 'ready' as const },
];

const RESULT = {
  id: 'late-1',
  path: '/Users/me/Pictures/late.jpg',
  name: 'late.jpg',
  kind: 'photo' as const,
  score: 0.9,
  matchType: 'semantic' as const,
  snippet: 'the bridge at dusk',
  folderId: 'f-pics',
};

function state(over: Partial<AppState['indexing']> = {}, models?: Partial<AppState['models']>): AppState {
  return {
    folders: FOLDERS,
    indexing: {
      status: 'running',
      processed: 4,
      total: 40,
      elapsedSeconds: 1,
      filesPerSecond: 2,
      errors: [],
      ...over,
    },
    models: { ready: false, downloading: true, progress: 0.4, message: '', ...models },
    settings: { ...DEFAULT_SETTINGS },
    errors: [],
  };
}

/**
 * A backend whose index and models become available partway through, driven by
 * `advance()`. `search` answers from `available`, so an unchanged query returns
 * nothing until availability arrives.
 */
function controllable() {
  let current = state();
  let available = false;
  const search = vi.fn<Backend['search']>(async (request: SearchRequest) =>
    available
      ? { query: request.query, results: [RESULT], total: 1, semanticReady: true, warnings: [] }
      : { query: request.query, results: [], total: 0, semanticReady: false, warnings: [] },
  );

  const backend = createFixtureBackend({ search, getState: async () => current });

  return {
    backend,
    search,
    currentState: () => current,
    /** What a search can find right now. */
    answer: async (request: SearchRequest): Promise<SearchResponse> =>
      available
        ? { query: request.query, results: [RESULT], total: 1, semanticReady: true, warnings: [] }
        : { query: request.query, results: [], total: 0, semanticReady: false, warnings: [] },
    /** Indexing finished and the new file is now findable. */
    finishIndexing() {
      current = state({ status: 'completed', processed: 40, total: 40, elapsedSeconds: 20 });
      available = true;
    },
    /** Models became ready. The index itself has not moved. */
    readyModels() {
      current = state({}, { ready: true, downloading: false, progress: 1 });
      available = true;
    },
    /** Progress counters only. Nothing is findable that was not already. */
    tickProgress(processed: number) {
      current = state({ processed, elapsedSeconds: processed / 2 });
    },
  };
}

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
});

afterEach(() => {
  vi.useRealTimers();
  setBackendForTesting(null);
});

/** Advances past the search debounce and the poll interval together. */
async function settle(ms = 3000) {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

describe('index poll liveness', () => {
  it('re-searches once when indexing completes and new results exist', async () => {
    const ctl = controllable();
    setBackendForTesting(ctl.backend);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<App />);

    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge');
    await settle();

    // Nothing is findable yet, so the honest answer is an empty, lexical-only
    // response. No error is shown, because nothing failed.
    await waitFor(() => expect(screen.getByText('No Assets Found')).toBeInTheDocument());
    const callsBefore = ctl.search.mock.calls.length;

    await act(async () => {
      ctl.finishIndexing();
      await vi.advanceTimersByTimeAsync(3000);
    });

    expect(ctl.search.mock.calls.length).toBeGreaterThan(callsBefore);
    await waitFor(() => expect(screen.getByRole('listbox', { name: 'Photos' })).toBeInTheDocument());
  });

  it('re-searches once when the models become ready', async () => {
    const ctl = controllable();
    setBackendForTesting(ctl.backend);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<App />);

    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge');
    await settle();
    await waitFor(() => expect(screen.getByText('No Assets Found')).toBeInTheDocument());
    const callsBefore = ctl.search.mock.calls.length;

    await act(async () => {
      ctl.readyModels();
      await vi.advanceTimersByTimeAsync(3000);
    });

    expect(ctl.search.mock.calls.length).toBeGreaterThan(callsBefore);
  });

  it('does not re-search when only progress counters move', async () => {
    const ctl = controllable();
    setBackendForTesting(ctl.backend);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<App />);

    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge');
    await settle();
    const callsBefore = ctl.search.mock.calls.length;

    for (const processed of [8, 16, 24, 32]) {
      await act(async () => {
        ctl.tickProgress(processed);
        await vi.advanceTimersByTimeAsync(1500);
      });
    }

    // F3's guarantee has to survive: a busy counter is not availability.
    expect(ctl.search.mock.calls.length).toBe(callsBefore);
  });

  it('coalesces a completion into a single search, not one per poll tick', async () => {
    const ctl = controllable();
    setBackendForTesting(ctl.backend);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<App />);

    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge');
    await settle();
    const callsBefore = ctl.search.mock.calls.length;

    await act(async () => {
      ctl.finishIndexing();
      // Several poll intervals pass with no further change.
      await vi.advanceTimersByTimeAsync(6000);
    });

    // One refresh for the material change, not one per 1200ms tick.
    expect(ctl.search.mock.calls.length).toBe(callsBefore + 1);
  });

  it('does not let a stale in-flight response overwrite post-completion results', async () => {
    const ctl = controllable();
    let release: (() => void) | null = null;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    // The first search never settles until released, so it is still in flight
    // when the completion refresh issues a second one that does.
    let hold = true;
    const search = vi.fn<Backend['search']>(async (request: SearchRequest) => {
      if (hold) await gate;
      return ctl.answer(request);
    });
    const backend = createFixtureBackend({ search, getState: async () => ctl.currentState() });
    setBackendForTesting(backend);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<App />);

    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge');
    await settle();
    expect(search).toHaveBeenCalledTimes(1);

    // Indexing completes: the refresh finds the new file.
    await act(async () => {
      hold = false;
      ctl.finishIndexing();
      await vi.advanceTimersByTimeAsync(3000);
    });
    await waitFor(() => expect(screen.getByRole('listbox', { name: 'Photos' })).toBeInTheDocument());

    // The first, empty answer finally arrives. It must not wipe the newer set.
    await act(async () => {
      hold = true;
      release?.();
      await gate;
      await vi.advanceTimersByTimeAsync(500);
    });

    expect(screen.getByRole('listbox', { name: 'Photos' })).toBeInTheDocument();
  });
});