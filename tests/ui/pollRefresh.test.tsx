import { StrictMode } from 'react';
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

/**
 * A backend whose published corpus can be swapped while every other visible
 * piece of state stays byte for byte the same.
 *
 * `idle` selects the fully idle panel: indexing terminal, no model downloading.
 * That is the default state a real panel spends nearly all of its life in, and the
 * one the previous busy-gated tests never exercised.
 */
function corpus(options: { idle?: boolean } = {}) {
  // Terminal, so the status-transition signal does NOT move.
let revision: unknown = 1;
  let results = [RESULT];
  let folders = FOLDERS;
  const search = vi.fn<Backend['search']>(async (request: SearchRequest) => ({
    query: request.query,
    results,
    total: results.length,
    semanticReady: false,
    warnings: [],
  }));
  const getState = vi.fn(async (): Promise<AppState> => ({
    folders,
    // Terminal, so the status-transition signal does NOT move.
    indexing: {
      status: 'completed',
      processed: 40,
      total: 40,
      elapsedSeconds: 20,
      filesPerSecond: 0,
      errors: [],
    },
    // By default downloading, so the pre-existing busy gate keeps the poll
    // running. `idle` turns that off: nothing is moving at all, which is the
    // state a real panel spends almost all of its life in.
    models: options.idle
      ? { ready: false, downloading: false, progress: 0, message: 'Models are not loaded yet.' }
      : { ready: false, downloading: true, progress: 0.4, message: '' },
    settings: { ...DEFAULT_SETTINGS },
    errors: [],
    corpusRevision: revision as number | undefined,
  }));
  const backend = createFixtureBackend({ search, getState });

  return {
    backend,
    search,
    getState,
    /** Publish a new index generation without touching status or settings. */
    publish(next: unknown, nextResults = results) {
      revision = next;
      results = nextResults;
    },
    /** The folder backing the query's scope no longer exists. */
    revokeFolder() {
      folders = [];
    },
    revision: () => revision,
    /** What the published corpus currently contains. */
    corpus: () => results,
  };
}

/**
 * The representative workflow: an index republished at a new revision while
 * status, settings and models all stay the same, the query staying exactly what
 * it was, the new results actually on screen afterwards, and no further search
 * for the revision that then holds steady.
 */
it('re-runs the unchanged query once and shows the republished results', async () => {
  const ctl = corpus();
  setBackendForTesting(ctl.backend);
  const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
  render(<App />);

  const field = screen.getByRole('combobox', { name: /search your library/i });
  await user.click(field);
  await user.type(field, 'bridge');
  await settle();
  await waitFor(() => expect(screen.getByText('late.jpg')).toBeInTheDocument());
  const before = ctl.search.mock.calls.length;
  expect(before).toBe(1);

  // Same `completed`. Same settings. Same models. New published index.
  await act(async () => {
    ctl.publish(2, [RESULT, REPUBLISHED]);
    await vi.advanceTimersByTimeAsync(3000);
  });

  // The query itself never changed.
  expect(field).toHaveValue('bridge');
  await waitFor(() => expect(screen.getByText('republished.jpg')).toBeInTheDocument());
  // Exactly once for the revision, not once per poll tick.
  expect(ctl.search.mock.calls.length).toBe(before + 1);

  // And a revision that then holds steady publishes nothing further.
  await act(async () => {
    await vi.advanceTimersByTimeAsync(9000);
  });
  expect(ctl.search.mock.calls.length).toBe(before + 1);
});

const REPUBLISHED = {
  ...RESULT,
  id: 'republished-2',
  name: 'republished.jpg',
  path: '/Users/me/Pictures/republished.jpg',
};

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
    await waitFor(() => expect(screen.getByRole('listbox', { name: 'Images' })).toBeInTheDocument());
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
    await waitFor(() => expect(screen.getByRole('listbox', { name: 'Images' })).toBeInTheDocument());

    // The first, empty answer finally arrives. It must not wipe the newer set.
    await act(async () => {
      hold = true;
      release?.();
      await gate;
      await vi.advanceTimersByTimeAsync(500);
    });

    expect(screen.getByRole('listbox', { name: 'Images' })).toBeInTheDocument();
  });
});

/**
 * `corpusRevision`: the published-index freshness signal.
 *
 * The gap it closes, stated exactly: a removal, a rename, a rescan or a delete
 * can complete entirely BETWEEN two `getState` polls, so the panel sees the same
 * `completed` status and the same settings before and after, and nothing tells it
 * the corpus it is displaying has been superseded. The backend bumps one unsigned
 * integer when `refresh_index` successfully replaces the published index, and the
 * panel re-runs its current query once per distinct published revision.
 *
 * What this is not: a watcher, a file notification, a live index, or a claim that
 * anything was really indexed. These drive the real component and the real hook
 * against a controlled backend whose synthetic states are patched under a timer.
 *
 * The poll only runs while indexing is `running` or the models are downloading,
 * so these states keep `models.downloading` true with a steady `completed` status.
 * That holds the availability signal constant, which is the point: the revision
 * has to be visible to the panel as a signal in its own right. The consequence is
 * reported honestly in the handoff: a revision published while the panel is fully
 * idle is not observed, because no poll is running to observe it.
 */
describe('corpus revision freshness', () => {

  it('does not re-search when the poll keeps reporting the same revision', async () => {
    const ctl = corpus();
    setBackendForTesting(ctl.backend);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<App />);

    await user.click(screen.getByRole('combobox', { name: /search your library/i }));
    await user.type(screen.getByRole('combobox', { name: /search your library/i }), 'bridge');
    await settle();
    const before = ctl.search.mock.calls.length;

    await act(async () => {
      await vi.advanceTimersByTimeAsync(12000);
    });

    // Ten poll intervals, one revision, one answer. The F3 guarantee plus one.
    expect(ctl.search.mock.calls.length).toBe(before);
  });

  it('does not repeat the first search just because it learned a revision at boot', async () => {
    const ctl = corpus();
    setBackendForTesting(ctl.backend);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<App />);

    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge');
    await settle();

    // The debounced search already covers the first observation. Treating it as a
    // change would double every query on startup.
    expect(ctl.search.mock.calls.length).toBe(1);
  });

  it('refreshes once for a backwards revision, which a backend restart can report', async () => {
    const ctl = corpus();
    setBackendForTesting(ctl.backend);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<App />);

    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge');
    await settle();
    const before = ctl.search.mock.calls.length;

    await act(async () => {
      ctl.publish(0, [RESULT, REPUBLISHED]);
      await vi.advanceTimersByTimeAsync(3000);
    });

    // A lower number is not proof the corpus is older, so it refreshes once and
    // then settles. No persisted monotonicity is claimed.
    await waitFor(() => expect(screen.getByText('republished.jpg')).toBeInTheDocument());
    await act(async () => {
      await vi.advanceTimersByTimeAsync(6000);
    });
    expect(ctl.search.mock.calls.length).toBe(before + 1);
  });

  const MALFORMED: Array<[string, unknown]> = [
    ['not a number', Number.NaN],
    ['a string', '2'],
    ['negative', -1],
    ['infinite', Number.POSITIVE_INFINITY],
    ['fractional', 1.5],
  ];

  it.each(MALFORMED)('ignores a %s revision instead of spinning on it', async (_label, value) => {
    const ctl = corpus();
    setBackendForTesting(ctl.backend);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<App />);

    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge');
    await settle();
    const before = ctl.search.mock.calls.length;

    await act(async () => {
      ctl.publish(value);
      await vi.advanceTimersByTimeAsync(9000);
    });

    // Coercing `undefined` to 0 or comparing NaN with `!==` would search on every
    // single poll. A value that is not an unsigned safe integer carries no
    // information, so it is treated as absent.
    expect(ctl.search.mock.calls.length).toBe(before);
  });

  it('falls back to the status transition when the revision is absent, and stays quiet otherwise', async () => {
    let current = state({ status: 'running', processed: 4, total: 40 });
    let available = false;
    const search = vi.fn<Backend['search']>(async (request: SearchRequest) =>
      available
        ? { query: request.query, results: [RESULT], total: 1, semanticReady: true, warnings: [] }
        : { query: request.query, results: [], total: 0, semanticReady: false, warnings: [] },
    );
    // A legacy or mocked backend that simply omits the field.
    const backend = createFixtureBackend({ search, getState: async () => current });
    setBackendForTesting(backend);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<App />);

    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge');
    await settle();
    await waitFor(() => expect(screen.getByText('No Assets Found')).toBeInTheDocument());
    const before = ctl0(search);

    // Ten polls, no revision ever, status never changes: nothing new to show.
    await act(async () => {
      await vi.advanceTimersByTimeAsync(12000);
    });
    expect(search.mock.calls.length).toBe(before);

    // The pre-existing signal still works, unchanged.
    await act(async () => {
      current = state({ status: 'completed', processed: 40, total: 40, elapsedSeconds: 20 });
      available = true;
      await vi.advanceTimersByTimeAsync(3000);
    });
    await waitFor(() => expect(screen.getByRole('listbox', { name: 'Images' })).toBeInTheDocument());
    expect(search.mock.calls.length).toBe(before + 1);
  });

  it('does not let a response from before the republication land on screen', async () => {
    const ctl = corpus();
    let release: (() => void) | null = null;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    let hold = true;
    const search = vi.fn<Backend['search']>(async (request: SearchRequest) => {
      if (hold) await gate;
      // Whatever the published corpus holds right now, so the refresh after the
      // republication answers with the new set and the stale one answers with the
      // old. A frozen result list would make both identical and prove nothing.
      const current = ctl.corpus();
      return {
        query: request.query,
        results: current,
        total: current.length,
        semanticReady: false,
        warnings: [],
      };
    });
    const backend = createFixtureBackend({
      search,
      getState: async (): Promise<AppState> => {
        const base = await ctl.backend.getState();
        return { ...base, corpusRevision: ctl.revision() as number };
      },
    });
    setBackendForTesting(backend);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<App />);

    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge');
    await settle();
    expect(search).toHaveBeenCalledTimes(1);

    // A new revision is published while the first search is still in flight.
    await act(async () => {
      hold = false;
      ctl.publish(2, [REPUBLISHED]);
      await vi.advanceTimersByTimeAsync(3000);
    });
    await waitFor(() => expect(screen.getByText('republished.jpg')).toBeInTheDocument());

    // The superseded answer arrives last and must not wipe the newer set.
    await act(async () => {
      hold = true;
      release?.();
      await gate;
      await vi.advanceTimersByTimeAsync(500);
    });

    expect(screen.getByText('republished.jpg')).toBeInTheDocument();
    expect(screen.queryByText('late.jpg')).toBeNull();
  });

  it('clears the old results and sends no search when the scope no longer resolves', async () => {
    const ctl = corpus();
    setBackendForTesting(ctl.backend);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<App />);

    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge in:Pictures');
    await settle();
    await waitFor(() => expect(screen.getByText('late.jpg')).toBeInTheDocument());
    const before = ctl.search.mock.calls.length;

    // The folder is revoked AND the index is republished together, which is what
    // removing a folder from the panel actually looks like from in here.
    await act(async () => {
      ctl.revokeFolder();
      ctl.publish(2);
      await vi.advanceTimersByTimeAsync(3000);
    });

    // An unusable scope is refused, not searched loosely: widening it to the
    // whole library would show results the query never asked for.
    expect(ctl.search.mock.calls.length).toBe(before);
    // The refusal is reported twice on purpose: on the scope control that cannot be
    // resolved, and as the search error. Either one is honest; both are checked by
    // their container rather than by text, because the wording appears twice.
    await waitFor(() =>
      expect(document.querySelectorAll('.scopes-error').length).toBeGreaterThan(0),
    );
    expect(
      Array.from(document.querySelectorAll('.scopes-error')).some((node) =>
        /matches nothing|no indexed folder matches/i.test(node.textContent ?? ''),
      ),
    ).toBe(true);
    // Waited for, not sampled: the clear and the message land in the same flush.
    await waitFor(() => expect(screen.queryByText('late.jpg')).toBeNull());
  });
});

/** Read a call count without the noise of a fresh assertion site. */
function ctl0(spy: { mock: { calls: unknown[] } }): number {
  return spy.mock.calls.length;
}

/**
 * A fully idle panel, which is where a real panel spends nearly all of its time.
 *
 * The receiver tests above hold `models.downloading` true, so the pre-existing
 * busy gate keeps the 1200ms interval alive and they prove the receiver in
 * isolation. That is not the same claim. Under real use the folder removal, the
 * rename or the background rescan completes while nothing is indexing and no
 * model is downloading, so the old gate stopped the interval and no poll was ever
 * issued to observe the publication: `completed` -> `completed` stayed invisible
 * exactly when it mattered.
 *
 * The interval is the same one, with the same 1200ms period and the same cleanup.
 * What changed is the condition under which it stops existing.
 */
describe('idle corpus publication', () => {
  it('observes a republication while nothing at all is moving', async () => {
    const ctl = corpus({ idle: true });
    setBackendForTesting(ctl.backend);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<App />);

    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge');
    await settle();
    await waitFor(() => expect(screen.getByText('late.jpg')).toBeInTheDocument());

    // The precondition this whole slice exists for: idle, and still polling.
    const idle = await ctl.backend.getState();
    expect(idle.indexing.status).toBe('completed');
    expect(idle.models.downloading).toBe(false);
    expect(idle.models.ready).toBe(false);
    expect(ctl.getState.mock.calls.length, 'the idle panel is still asking for state').toBeGreaterThan(
      1,
    );
    const before = ctl.search.mock.calls.length;
    const statesBefore = ctl.getState.mock.calls.length;

    // A background rescan replaces the published index. Status, settings, models
    // and the query are all byte for byte identical.
    await act(async () => {
      ctl.publish(2, [RESULT, REPUBLISHED]);
      await vi.advanceTimersByTimeAsync(3000);
    });

    expect(field).toHaveValue('bridge');
    await waitFor(() => expect(screen.getByText('republished.jpg')).toBeInTheDocument());
    expect(ctl.search.mock.calls.length, 'one refresh for the one new generation').toBe(
      before + 1,
    );
    expect(
      ctl.getState.mock.calls.length - statesBefore,
      'and it came from repeated polls, not from a second poller',
    ).toBeGreaterThan(1);
  });

  it('keeps polling a steady idle panel without ever re-running the query', async () => {
    const ctl = corpus({ idle: true });
    setBackendForTesting(ctl.backend);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<App />);

    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge');
    await settle();
    const searches = ctl.search.mock.calls.length;
    const states = ctl.getState.mock.calls.length;

    await act(async () => {
      await vi.advanceTimersByTimeAsync(12000);
    });

    // Ten intervals of state, one generation, one answer. Polling is not searching.
    expect(ctl.getState.mock.calls.length - states).toBeGreaterThanOrEqual(10);
    expect(ctl.search.mock.calls.length).toBe(searches);
  });

  it('still refuses an unusable scope while idle, with no search at all', async () => {
    const ctl = corpus({ idle: true });
    setBackendForTesting(ctl.backend);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    render(<App />);

    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge in:Pictures');
    await settle();
    await waitFor(() => expect(screen.getByText('late.jpg')).toBeInTheDocument());
    const before = ctl.search.mock.calls.length;

    await act(async () => {
      ctl.revokeFolder();
      ctl.publish(2);
      await vi.advanceTimersByTimeAsync(3000);
    });

    expect(ctl.search.mock.calls.length, 'zero backend searches on the new generation').toBe(
      before,
    );
    await waitFor(() =>
      expect(document.querySelectorAll('.scopes-error').length).toBeGreaterThan(0),
    );
    await waitFor(() => expect(screen.queryByText('late.jpg')).toBeNull());
  });

  it('runs one interval, not two, and stops when the panel unmounts', async () => {
    const ctl = corpus({ idle: true });
    setBackendForTesting(ctl.backend);
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    // The app is mounted in StrictMode in production, which mounts, unmounts and
    // remounts every effect. Two intervals from that would double the whole poll.
    const view = render(
      <StrictMode>
        <App />
      </StrictMode>,
    );

    await user.click(screen.getByRole('combobox', { name: /search your library/i }));
    await settle();
    const states = ctl.getState.mock.calls.length;

    await act(async () => {
      await vi.advanceTimersByTimeAsync(12000);
    });

    // Twelve seconds is ten intervals. StrictMode's extra mount must not double
    // them, so this is an upper bound rather than an exact count.
    const polls = ctl.getState.mock.calls.length - states;
    expect(polls).toBeGreaterThanOrEqual(10);
    expect(polls, 'no duplicated interval').toBeLessThanOrEqual(12);

    view.unmount();
    const afterUnmount = ctl.getState.mock.calls.length;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(12000);
    });

    // The cleanup is what stops the panel talking to a backend it no longer shows.
    expect(ctl.getState.mock.calls.length, 'the interval was cleared on unmount').toBe(
      afterUnmount,
    );
  });
});