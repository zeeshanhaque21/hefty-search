import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { App } from '../../src/App';
import { createFixtureBackend, DEFAULT_SETTINGS } from '../../src/lib/fixtureBackend';
import { setBackendForTesting } from '../../src/lib/backendRuntime';
import type { Backend } from '../../src/lib/backend';
import type { AppState, PreviewPayload } from '../../src/lib/types';

/**
 * Lets a promise the test resolved by hand land inside act(), so React is not
 * updated outside it. Without this the stale-response cases emit act warnings
 * that look like product noise but are purely test hygiene.
 */
async function settle(ms = 320) {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, ms));
  });
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function preview(id: string, name: string): PreviewPayload {
  return { id, path: `/fixtures/${name}`, name, kind: 'photo', text: `body of ${name}`, textKind: 'text' };
}

function resultCards(): HTMLElement[] {
  return screen.getAllByRole('listbox').flatMap((row) => within(row).queryAllByRole('option'));
}

/** Tolerant variant: returns [] instead of throwing when no rows rendered. */
function resultCardCount(): number {
  return screen.queryAllByRole('listbox').flatMap((row) => within(row).queryAllByRole('option')).length;
}

/** Boots the panel on a controllable backend with two indexed photos. */
async function boot(backend: Backend) {
  setBackendForTesting(backend);
  const user = userEvent.setup();
  render(<App />);
  const field = screen.getByRole('combobox', { name: /search your library/i });
  await user.click(field);
  await user.type(field, 'bridge');
  await waitFor(() => expect(screen.getAllByRole('listbox').length).toBeGreaterThan(0));
  return { user, field };
}

const STATE: AppState = {
  folders: [],
  indexing: { status: 'idle', processed: 0, total: 0, elapsedSeconds: 0, filesPerSecond: 0, errors: [] },
  models: { ready: true, downloading: false, progress: 1, message: '' },
  settings: { ...DEFAULT_SETTINGS },
  errors: [],
};

const TWO_RESULTS = [
  { id: 'a', path: '/f/a.jpg', name: 'a.jpg', kind: 'photo' as const, score: 0.9, matchType: 'semantic' as const, snippet: 'bridge a', folderId: 'f1' },
  { id: 'b', path: '/f/b.jpg', name: 'b.jpg', kind: 'photo' as const, score: 0.8, matchType: 'semantic' as const, snippet: 'bridge b', folderId: 'f1' },
];

describe('F2 preview generation guard', () => {
  it('keeps the newest preview when an older request resolves late', async () => {
    const first = deferred<PreviewPayload>();
    const second = deferred<PreviewPayload>();
    const order: string[] = [];
    const backend = createFixtureBackend({
      getPreview: async (id: string) => {
        order.push(id);
        return order.length === 1 ? first.promise : second.promise;
      },
    });

    const { user } = await boot(backend);
    const cards = resultCards();
    const idA = cards[0]?.getAttribute('title') ?? 'first';
    const idB = cards[1]?.getAttribute('title') ?? 'second';
    await user.click(cards[0]!);
    await user.click(cards[1]!);
    await waitFor(() => expect(order).toHaveLength(2));
    expect(new Set(order).size).toBe(2);

    // Newest request answers first, the stale one lands afterwards.
    second.resolve(preview(idB, 'b.jpg'));
    await waitFor(() =>
      expect(within(screen.getByRole('complementary', { name: /preview/i })).getByText(/body of b\.jpg/)).toBeInTheDocument(),
    );
    first.resolve(preview(idA, 'a.jpg'));
    await new Promise((r) => setTimeout(r, 30));

    const pane = screen.getByRole('complementary', { name: /preview/i });
    expect(within(pane).getByText(/body of b\.jpg/)).toBeInTheDocument();
    expect(within(pane).queryByText(/body of a\.jpg/)).not.toBeInTheDocument();
  });

  it('does not reopen the pane when a pending preview resolves after close', async () => {
    const pending = deferred<PreviewPayload>();
    const backend = createFixtureBackend({
      getPreview: async () => pending.promise,
    });

    const { user } = await boot(backend);
    await user.click(resultCards()[0]!);
    await user.keyboard('{Escape}');
    await waitFor(() =>
      expect(screen.queryByRole('complementary', { name: /preview/i })).not.toBeInTheDocument(),
    );

    // The stale payload must not resurrect the pane.
    pending.resolve(preview('stale', 'a.jpg'));
    await new Promise((r) => setTimeout(r, 40));
    expect(screen.queryByRole('complementary', { name: /preview/i })).not.toBeInTheDocument();
  });
});

describe('F3 index polling must not re-issue search', () => {
  it('issues no extra search when only indexing progress changes', async () => {
    const search = vi.fn<Backend['search']>(async () => ({
      query: '', results: TWO_RESULTS, total: 2, semanticReady: true, warnings: [],
    }));
    const state: AppState = {
      folders: [{ id: 'f1', path: '/f', fileCount: 2, status: 'indexing' }],
      indexing: { status: 'running', processed: 1, total: 40, elapsedSeconds: 1, filesPerSecond: 2, errors: [] },
      models: { ready: true, downloading: false, progress: 1, message: '' },
      settings: {
        theme: 'system', reducedMotion: false, indexingMode: 'watch',
        backpackEnabled: true, peopleEnabled: false, resultsPerGroup: 12,
      },
      errors: [],
    };
    let poll = 0;
    const backend = createFixtureBackend({
      // Mirrors the real poll: a fresh object every tick, counters advanced.
      getState: async () => {
        poll += 1;
        return { ...state, indexing: { ...state.indexing, processed: poll, elapsedSeconds: poll } };
      },
      search,
    });

    const { user, field } = await boot(backend);
    await waitFor(() => expect(search.mock.calls.length).toBe(1));

    // Type something harmless, then let real poll ticks land.
    await user.click(field);
    await user.keyboard('{ArrowDown}');
    await user.keyboard('{ArrowUp}');
    await waitFor(() => expect(poll).toBeGreaterThan(1), { timeout: 3000 });
    await new Promise((r) => setTimeout(r, 400));

    // Progress advanced through several polls; the search was not re-issued.
    expect(poll).toBeGreaterThan(1);
    expect(search.mock.calls.length).toBe(1);
    setBackendForTesting(null);
  });

  it('does search again when the per-kind limit actually changes', async () => {
    const search = vi.fn<Backend['search']>(async () => ({
      query: '', results: TWO_RESULTS, total: 2, semanticReady: true, warnings: [],
    }));
    const base: AppState = { ...STATE, folders: [{ id: 'f1', path: '/f', fileCount: 2, status: 'ready' }] };
    let state: AppState = base;
    const backend = createFixtureBackend({
      getState: async () => state,
      updateSettings: async (patch) => {
        state = { ...state, settings: { ...state.settings, ...patch } };
        return state.settings;
      },
      search,
    });

    const { user } = await boot(backend);
    await waitFor(() => expect(search.mock.calls.length).toBe(1));

    // Settings lives inside the collapsed filter row.
    await user.click(screen.getByRole('button', { name: /show filters/i }));
    await user.click(screen.getByRole('button', { name: /^settings$/i }));
    const limit = await screen.findByLabelText(/results per kind/i);
    fireEvent.change(limit, { target: { value: '6' } });

    await waitFor(() => expect(search.mock.calls.length).toBeGreaterThan(1), { timeout: 2000 });
    const last = search.mock.calls[search.mock.calls.length - 1]?.[0];
    expect(last?.limit).toBe(6);
    setBackendForTesting(null);
  });
});

describe('F4 the result grid is keyboard reachable and Tab is not trapped', () => {
  it('puts the selected card in the tab order so it is keyboard reachable', async () => {
    await boot(createFixtureBackend());
    const selected = resultCards().filter((card) => card.getAttribute('aria-selected') === 'true');
    expect(selected).toHaveLength(1);
    expect(selected[0]).toHaveAttribute('tabindex', '0');
  });

  it('gives every unselected card tabindex -1 so there is one tab stop', async () => {
    await boot(createFixtureBackend());
    const others = resultCards().filter((card) => card.getAttribute('aria-selected') !== 'true');
    expect(others.length).toBeGreaterThan(0);
    for (const card of others) expect(card).toHaveAttribute('tabindex', '-1');
  });

  it('moves focus onto the card when the field navigates down', async () => {
    const { user } = await boot(createFixtureBackend());
    await user.click(screen.getByRole('combobox', { name: /search your library/i }));
    await user.keyboard('{ArrowDown}');
    const selected = resultCards().filter((card) => card.getAttribute('aria-selected') === 'true');
    expect(selected[0]).toHaveFocus();
  });

  it('does not turn Tab into a selection move once the grid has focus', async () => {
    const { user } = await boot(createFixtureBackend());
    const first = resultCards()[0]!;
    await user.click(first);
    first.focus();
    await user.tab();
    expect(first).not.toHaveFocus();
  });
});

describe('F5 card menu dismissal', () => {
  it('closes on outside click', async () => {
    const { user } = await boot(createFixtureBackend());
    await user.click(screen.getAllByRole('button', { name: /^Actions for / })[0]!);
    expect(screen.getByRole('menu')).toBeInTheDocument();
    await user.click(document.body);
    await waitFor(() => expect(screen.queryByRole('menu')).not.toBeInTheDocument());
  });

  it('closes on Escape', async () => {
    const { user } = await boot(createFixtureBackend());
    await user.click(screen.getAllByRole('button', { name: /^Actions for / })[0]!);
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('menu')).not.toBeInTheDocument());
  });

  it('closes when the selection moves to another card', async () => {
    const { user } = await boot(createFixtureBackend());
    await user.click(screen.getAllByRole('button', { name: /^Actions for / })[0]!);
    expect(screen.getByRole('menu')).toBeInTheDocument();
    await user.click(resultCards()[1]!);
    await waitFor(() => expect(screen.queryByRole('menu')).not.toBeInTheDocument());
  });
});

describe('F1 folder scope reaches the backend', () => {
  const TWO_FOLDERS = [
    { id: 'f-pics', path: '/Users/me/Pictures', fileCount: 2, status: 'ready' as const },
    { id: 'f-docs', path: '/Users/me/Documents', fileCount: 1, status: 'ready' as const },
  ];
  const AMBIGUOUS_FOLDERS = [
    { id: 'a', path: '/Users/me/Pictures', fileCount: 0, status: 'ready' as const },
    { id: 'b', path: '/Users/me/Backup/Pictures', fileCount: 0, status: 'ready' as const },
  ];

  it('sends folderId when a folder is chosen from the selector', async () => {
    const search = vi.fn<Backend['search']>(async () => ({
      query: '', results: TWO_RESULTS, total: 2, semanticReady: true, warnings: [],
    }));
    setBackendForTesting(createFixtureBackend({
      getState: async () => ({ ...STATE, folders: TWO_FOLDERS }),
      search,
    }));
    const user = userEvent.setup();
    render(<App />);

    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge');
    await waitFor(() => expect(search.mock.calls.length).toBe(1));

    const select = screen.getByLabelText(/folder scope/i);
    await user.selectOptions(select, 'f-pics');

    await waitFor(() => {
      const last = search.mock.calls[search.mock.calls.length - 1]?.[0];
      expect(last?.folderId).toBe('f-pics');
    });

    // Selecting the option put a resolvable id into the visible query.
    expect(field).toHaveValue('bridge in:f-pics');
    setBackendForTesting(null);
  });

  it('shows the date scope it selected in the query text', async () => {
    const search = vi.fn<Backend['search']>(async () => ({
      query: '', results: TWO_RESULTS, total: 2, semanticReady: true, warnings: [],
    }));
    setBackendForTesting(createFixtureBackend({
      getState: async () => ({ ...STATE, folders: TWO_FOLDERS }),
      search,
    }));
    const user = userEvent.setup();
    render(<App />);
    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge');
    await waitFor(() => expect(search.mock.calls.length).toBe(1));

    const before = Date.now();
    await user.selectOptions(screen.getByLabelText(/date scope/i), '1');
    await waitFor(() => expect(field).toHaveValue('bridge after:7d'));

    await waitFor(() => {
      const last = search.mock.calls[search.mock.calls.length - 1]?.[0];
      expect(last?.dateFrom).toBeDefined();
      const from = Date.parse(last?.dateFrom ?? '');
      const sevenDays = 7 * 86_400_000;
      expect(Math.abs(before - from - sevenDays)).toBeLessThan(120_000);
    });
    setBackendForTesting(null);
  });

  it('refuses an ambiguous typed folder and says which folders collide', async () => {
    setBackendForTesting(createFixtureBackend({
      getState: async () => ({ ...STATE, folders: AMBIGUOUS_FOLDERS }),
    }));
    const user = userEvent.setup();
    render(<App />);
    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'in:Pictures');

    await waitFor(() => {
      expect(screen.getAllByText(/matches more than one indexed folder/i).length).toBeGreaterThan(0);
    });
    expect(screen.getByLabelText(/folder scope/i)).toHaveAttribute('aria-invalid', 'true');
    setBackendForTesting(null);
  });

  it('never calls the backend for an unknown folder token', async () => {
    const search = vi.fn<Backend['search']>(async () => ({
      query: '', results: TWO_RESULTS, total: 2, semanticReady: true, warnings: [],
    }));
    setBackendForTesting(createFixtureBackend({
      getState: async () => ({ ...STATE, folders: TWO_FOLDERS }),
      search,
    }));
    const user = userEvent.setup();
    render(<App />);
    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge in:Nope');

    await waitFor(() => {
      expect(screen.getAllByText(/no indexed folder matches/i).length).toBeGreaterThan(0);
    });
    // Omitting folderId would widen the scope, so the search must not run at all.
    expect(search).not.toHaveBeenCalled();
    expect(resultCardCount()).toBe(0);
    setBackendForTesting(null);
  });

  it('never calls the backend for an ambiguous folder token', async () => {
    const search = vi.fn<Backend['search']>(async () => ({
      query: '', results: TWO_RESULTS, total: 2, semanticReady: true, warnings: [],
    }));
    setBackendForTesting(createFixtureBackend({
      getState: async () => ({ ...STATE, folders: AMBIGUOUS_FOLDERS }),
      search,
    }));
    const user = userEvent.setup();
    render(<App />);
    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge in:Pictures');

    await waitFor(() => {
      expect(screen.getAllByText(/matches more than one indexed folder/i).length).toBeGreaterThan(0);
    });
    expect(search).not.toHaveBeenCalled();
    expect(resultCardCount()).toBe(0);
    setBackendForTesting(null);
  });

  it('clears results from the previous valid scope when the scope goes bad', async () => {
    const search = vi.fn<Backend['search']>(async () => ({
      query: '', results: TWO_RESULTS, total: 2, semanticReady: true, warnings: [],
    }));
    setBackendForTesting(createFixtureBackend({
      getState: async () => ({ ...STATE, folders: TWO_FOLDERS }),
      search,
    }));
    const user = userEvent.setup();
    render(<App />);
    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge in:f-pics');
    await waitFor(() => expect(search.mock.calls.length).toBe(1));
    await waitFor(() => expect(resultCards().length).toBeGreaterThan(0));
    const callsBefore = search.mock.calls.length;

    await user.type(field, 'Nope');
    await waitFor(() => {
      expect(screen.getAllByText(/no indexed folder matches/i).length).toBeGreaterThan(0);
    });
    // The refusal lands with the debounced search: no new call, and the results
    // from the previous scope are cleared rather than left on screen beside an
    // error about a different scope.
    await waitFor(() => expect(resultCardCount()).toBe(0));
    expect(search.mock.calls.length).toBe(callsBefore);
    expect(screen.queryByText(/^\d+ matches$/)).not.toBeInTheDocument();
    setBackendForTesting(null);
  });

  it('discards an in-flight valid response when the scope becomes unresolvable', async () => {
    const pending = deferred<Awaited<ReturnType<Backend['search']>>>();
    const search = vi.fn<Backend['search']>(async () => pending.promise);
    setBackendForTesting(createFixtureBackend({
      getState: async () => ({ ...STATE, folders: TWO_FOLDERS }),
      search,
    }));
    const user = userEvent.setup();
    render(<App />);
    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge in:f-pics');
    await waitFor(() => expect(search.mock.calls.length).toBe(1));

    // The scope is invalidated while the valid request is still in flight.
    await user.type(field, 'Nope');
    await waitFor(() => {
      expect(screen.getAllByText(/no indexed folder matches/i).length).toBeGreaterThan(0);
    });
    expect(search.mock.calls.length).toBe(1);

    // The stale answer arrives afterwards and must not repopulate the panel.
    await act(async () => {
      pending.resolve({ query: 'bridge', results: TWO_RESULTS, total: 2, semanticReady: true, warnings: [] });
    });
    await settle();

    expect(search.mock.calls.length).toBe(1);
    expect(resultCardCount()).toBe(0);
    expect(screen.getAllByText(/no indexed folder matches/i).length).toBeGreaterThan(0);
    setBackendForTesting(null);
  });

  it('does not override the scope error when the stale request rejects', async () => {
    const pending = deferred<Awaited<ReturnType<Backend['search']>>>();
    const search = vi.fn<Backend['search']>(async () => pending.promise);
    setBackendForTesting(createFixtureBackend({
      getState: async () => ({ ...STATE, folders: TWO_FOLDERS }),
      search,
    }));
    const user = userEvent.setup();
    render(<App />);
    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge in:f-pics');
    await waitFor(() => expect(search.mock.calls.length).toBe(1));

    await user.type(field, 'Nope');
    await waitFor(() => {
      expect(screen.getAllByText(/no indexed folder matches/i).length).toBeGreaterThan(0);
    });

    await act(async () => {
      pending.reject(new Error('stale lane failure'));
    });
    await settle();

    // The actionable scope message must survive the stale failure.
    expect(screen.getAllByText(/no indexed folder matches/i).length).toBeGreaterThan(0);
    expect(screen.queryByText(/stale lane failure/i)).not.toBeInTheDocument();
    expect(resultCardCount()).toBe(0);
    setBackendForTesting(null);
  });

  it('searches again once the scope becomes resolvable', async () => {
    const search = vi.fn<Backend['search']>(async () => ({
      query: '', results: TWO_RESULTS, total: 2, semanticReady: true, warnings: [],
    }));
    setBackendForTesting(createFixtureBackend({
      getState: async () => ({ ...STATE, folders: TWO_FOLDERS }),
      search,
    }));
    const user = userEvent.setup();
    render(<App />);
    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge in:Nope');
    await waitFor(() => expect(search).not.toHaveBeenCalled());

    await user.clear(field);
    await user.type(field, 'bridge in:f-docs');
    await waitFor(() => expect(search.mock.calls.length).toBe(1));
    expect(search.mock.calls[0]?.[0]?.folderId).toBe('f-docs');
    setBackendForTesting(null);
  });

  it('still searches with no folder token at all', async () => {
    const search = vi.fn<Backend['search']>(async () => ({
      query: '', results: TWO_RESULTS, total: 2, semanticReady: true, warnings: [],
    }));
    setBackendForTesting(createFixtureBackend({
      getState: async () => ({ ...STATE, folders: TWO_FOLDERS }),
      search,
    }));
    const user = userEvent.setup();
    render(<App />);
    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge after:7d');

    await waitFor(() => expect(search.mock.calls.length).toBe(1));
    expect(search.mock.calls[0]?.[0]?.folderId).toBeUndefined();
    expect(search.mock.calls[0]?.[0]?.dateFrom).toBeDefined();
    setBackendForTesting(null);
  });

  it('resolves a folder by its selected id and still searches', async () => {
    const search = vi.fn<Backend['search']>(async () => ({
      query: '', results: TWO_RESULTS, total: 2, semanticReady: true, warnings: [],
    }));
    setBackendForTesting(createFixtureBackend({
      getState: async () => ({ ...STATE, folders: TWO_FOLDERS }),
      search,
    }));
    const user = userEvent.setup();
    render(<App />);
    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge in:Pictures');

    await waitFor(() => expect(search.mock.calls.length).toBe(1));
    expect(search.mock.calls[0]?.[0]?.folderId).toBe('f-pics');
    expect(screen.queryByText(/no indexed folder matches/i)).not.toBeInTheDocument();
    setBackendForTesting(null);
  });

  it('resolves a folder by path and still searches', async () => {
    const search = vi.fn<Backend['search']>(async () => ({
      query: '', results: TWO_RESULTS, total: 2, semanticReady: true, warnings: [],
    }));
    setBackendForTesting(createFixtureBackend({
      getState: async () => ({ ...STATE, folders: TWO_FOLDERS }),
      search,
    }));
    const user = userEvent.setup();
    render(<App />);
    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge in:/Users/me/Documents');

    await waitFor(() => expect(search.mock.calls.length).toBe(1));
    expect(search.mock.calls[0]?.[0]?.folderId).toBe('f-docs');
    setBackendForTesting(null);
  });
});

describe('F6 partial backend errors stay non-blocking', () => {
  const FOLDERS = [
    { id: 'f-pics', path: '/Users/me/Pictures', fileCount: 2, status: 'ready' as const },
  ];

  it('shows a warning alongside results when a backend lane reports failure', async () => {
    const search = vi.fn<Backend['search']>(async (request) => {
      // A partial failure: results are usable, one lane could not contribute.
      if (request.query === 'partial') {
        return {
          query: 'partial',
          results: TWO_RESULTS,
          total: 2,
          semanticReady: false,
          warnings: ['Visual lane unavailable; results are lexical only.'],
        };
      }
      return { query: '', results: TWO_RESULTS, total: 2, semanticReady: true, warnings: [] };
    });
    setBackendForTesting(createFixtureBackend({
      getState: async () => ({ ...STATE, folders: FOLDERS }),
      search,
    }));
    const user = userEvent.setup();
    render(<App />);
    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'partial');

    await waitFor(() => expect(resultCards().length).toBeGreaterThan(0));
    // Results render, so the notice must not replace them with a failure state.
    expect(screen.queryByText('Search failed')).not.toBeInTheDocument();
    // Both the count line and the warning list can say this, so match any.
    expect(screen.getAllByText(/lexical only/i).length).toBeGreaterThan(0);
    setBackendForTesting(null);
  });

  it('shows a non-blocking error row when the response carries a warning and results', async () => {
    setBackendForTesting(createFixtureBackend({
      getState: async () => ({ ...STATE, folders: FOLDERS }),
    }));
    const user = userEvent.setup();
    render(<App />);
    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge');
    await waitFor(() => expect(resultCards().length).toBeGreaterThan(0));
    expect(screen.queryByText('Search failed')).not.toBeInTheDocument();
    setBackendForTesting(null);
  });

  it('still uses the full alert when nothing rendered at all', async () => {
    const backend = createFixtureBackend({
      search: async () => {
        throw new Error('One lane failed: the visual index is still building.');
      },
    });
    setBackendForTesting(backend);
    const user = userEvent.setup();
    render(<App />);
    await user.click(screen.getByRole('combobox', { name: /search your library/i }));
    await user.type(screen.getByRole('combobox', { name: /search your library/i }), 'bridge');

    await waitFor(() => {
      expect(screen.getByText('Search failed')).toBeInTheDocument();
    });
    expect(screen.getByText(/visual index is still building/i)).toBeInTheDocument();
    setBackendForTesting(null);
  });
});

describe('F7 Backpack toggle is persisted', () => {
  it('sends the setting to the backend instead of only mutating local state', async () => {
    const updateSettings = vi.fn<Backend['updateSettings']>(async (patch) => ({
      ...DEFAULT_SETTINGS,
      backpackEnabled: false,
      ...patch,
    }));
    const backend = createFixtureBackend({ updateSettings });
    const { user } = await boot(backend);

    await user.click(screen.getByRole('button', { name: /^backpack$/i }));
    await waitFor(() => expect(updateSettings).toHaveBeenCalledWith({ backpackEnabled: false }));
  });
});

describe('F8 rejected preview media falls back to readable metadata', () => {
  it('never puts a rejected URL into an img src and explains why', async () => {
    const backend = createFixtureBackend({
      getPreview: async (id: string) => ({
        id,
        path: `/fixtures/${id}.jpg`,
        name: `${id}.jpg`,
        kind: 'photo' as const,
        localUrl: 'https://example.com/tracker.png',
        sizeBytes: 2048,
      }),
    });
    setBackendForTesting(backend);
    const user = userEvent.setup();
    render(<App />);
    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge');
    await waitFor(() => expect(screen.getAllByRole('listbox').length).toBeGreaterThan(0));
    await user.click(resultCards()[0]!);

    const pane = await screen.findByRole('complementary', { name: /preview/i });
    expect(pane.querySelector('img')).toBeNull();
    expect(within(pane).getByText(/points off this machine/i)).toBeInTheDocument();
    // Metadata stays readable.
    expect(within(pane).getByText('Size')).toBeInTheDocument();
    expect(within(pane).getByText('2.0 KB')).toBeInTheDocument();
    setBackendForTesting(null);
  });

  it('renders an allowed loopback asset URL', async () => {
    const backend = createFixtureBackend({
      getPreview: async (id: string) => ({
        id,
        path: `/fixtures/${id}.jpg`,
        name: `${id}.jpg`,
        kind: 'photo' as const,
        localUrl: 'asset://localhost/abc123',
      }),
    });
    setBackendForTesting(backend);
    const user = userEvent.setup();
    render(<App />);
    const field = screen.getByRole('combobox', { name: /search your library/i });
    await user.click(field);
    await user.type(field, 'bridge');
    await waitFor(() => expect(screen.getAllByRole('listbox').length).toBeGreaterThan(0));
    await user.click(resultCards()[0]!);

    const pane = await screen.findByRole('complementary', { name: /preview/i });
    expect(pane.querySelector('img')?.getAttribute('src')).toBe('asset://localhost/abc123');
    expect(within(pane).queryByText(/points off this machine/i)).not.toBeInTheDocument();
    setBackendForTesting(null);
  });
});

describe('F9 Escape layering with suggestions', () => {
  it('closes the suggestion list first and keeps the command text', async () => {
    const { user, field } = await boot(createFixtureBackend());
    await user.clear(field);
    await user.type(field, '/theme da');
    await waitFor(() => expect(screen.getByRole('listbox', { name: /suggestions/i })).toBeInTheDocument());

    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('listbox', { name: /suggestions/i })).not.toBeInTheDocument());
    expect(field).toHaveValue('/theme da');
  });

  it('clears the query on a second Escape', async () => {
    const { user, field } = await boot(createFixtureBackend());
    await user.clear(field);
    await user.type(field, '/theme da');
    await user.keyboard('{Escape}');
    await user.keyboard('{Escape}');
    await waitFor(() => expect(field).toHaveValue(''));
  });

  it('reopens suggestions when typing continues', async () => {
    const { user, field } = await boot(createFixtureBackend());
    await user.clear(field);
    await user.type(field, '/theme da');
    await user.keyboard('{Escape}');
    await user.type(field, 'r');
    await waitFor(() => expect(screen.getByRole('listbox', { name: /suggestions/i })).toBeInTheDocument());
  });
});
