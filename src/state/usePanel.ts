import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import type { Backend } from '../lib/backend';
import { resolveBackend } from '../lib/backendRuntime';
import type { CommandHost } from '../lib/commands';
import type { PanelFocus } from '../lib/keyboard';
import { parseQuery, resolveSearchRequest } from '../lib/query';
import type {
  AppState,
  PreviewPayload,
  SearchResponse,
  SearchResult,
  Settings,
  ThemeMode,
} from '../lib/types';
import { BackendError } from '../lib/types';
import { applyTheme, prefersReducedMotion } from '../lib/theme';

export interface BackpackEntry {
  id: string;
  name: string;
  path: string;
  kind: SearchResult['kind'];
  thumbnailUrl?: string;
}

export interface Notice {
  message: string;
  tone: 'info' | 'error';
}

export type Surface = 'search' | 'settings' | 'indexing';

const SEARCH_DEBOUNCE_MS = 180;
const POLL_MS = 1200;

/**
 * People search has no backend command in docs/CONTRACTS.md yet, so the control
 * ships disabled rather than pretending it works.
 */
const PEOPLE_SEARCH_AVAILABLE = false;

function messageOf(error: unknown): string {
  if (error instanceof BackendError) return error.message;
  if (error instanceof Error) return error.message;
  if (typeof error === 'string') return error;
  return 'Something went wrong.';
}

export function usePanel() {
  // Resolved once per mount. A ref read during render is what this replaced.
  const [backend] = useState<Backend>(() => resolveBackend());

  const [appState, setAppState] = useState<AppState | null>(null);
  const [bootError, setBootError] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [caret, setCaret] = useState(0);
  const [response, setResponse] = useState<SearchResponse | null>(null);
  const [searchError, setSearchError] = useState<string | null>(null);
  const [searching, setSearching] = useState(false);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [focus, setFocus] = useState<PanelFocus>('field');
  const [surface, setSurface] = useState<Surface>('search');
  const [preview, setPreview] = useState<PreviewPayload | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [panelOpen, setPanelOpen] = useState(true);
  const [backpack, setBackpack] = useState<BackpackEntry[]>([]);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [renamingId, setRenamingId] = useState<string | null>(null);

  const notify = useCallback((message: string, tone: Notice['tone'] = 'info') => {
    setNotice({ message, tone });
  }, []);

  const refreshState = useCallback(async () => {
    try {
      const next = await backend.getState();
      setAppState(next);
      setBootError(null);
      return next;
    } catch (error) {
      setBootError(messageOf(error));
      return null;
    }
  }, [backend]);

  // Boot: load backend state, then apply the stored settings to the document.
  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const next = await backend.getState();
        if (cancelled) return;
        setAppState(next);
        setBootError(null);
      } catch (error) {
        if (!cancelled) setBootError(messageOf(error));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [backend]);

  const settings: Settings | null = appState?.settings ?? null;

  useEffect(() => {
    if (!settings) return;
    const resolved = applyTheme(settings.theme);
    document.documentElement.dataset.theme = resolved;
  }, [settings?.theme, settings]);

  useEffect(() => {
    if (!settings) return;
    const reduced = settings.reducedMotion || prefersReducedMotion();
    document.documentElement.dataset.motion = reduced ? 'reduced' : 'full';
  }, [settings?.reducedMotion, settings]);

  /*
   * The state poll, for as long as the panel is mounted.
   *
   * It used to run only while indexing was `running` or the models were
   * downloading, on the reasoning that a quiet panel has nothing to ask. That
   * reasoning was wrong once `corpusRevision` existed. The publication that
   * matters most is a removal, a rename, a rescan or a delete landing while the
   * panel sits idle: nothing is indexing, nothing is downloading, the status and
   * the settings and the models are all identical either side of it, and so the
   * poll had stopped. The freshness signal existed and was never observed, which
   * is the same as not having it.
   *
   * This is the SAME interval with the SAME 1200ms period and the SAME cleanup.
   * Only the condition under which it stops existing changed. There is no second
   * timer, no separate idle poller, no event subscription and no window listener:
   * dropping `indexingBusy` and `modelsBusy` from the dependency list also stops
   * the interval being torn down and rebuilt on every busy transition.
   *
   * Cost, stated rather than hidden: one `get_state` per 1200ms for as long as the
   * panel is open, instead of none when idle. On the native side that currently
   * costs more than it should, because the model status path re-verifies the whole
   * cache on every call; that is being fixed in the core, and this lane does not
   * paper over it by claiming the models are ready.
   *
   * Cleanup is load-bearing and unchanged: React StrictMode mounts, unmounts and
   * remounts this effect, and unmounting the panel must stop it talking to a
   * backend it no longer shows.
   */
  useEffect(() => {
    const timer = window.setInterval(() => {
      void refreshState();
    }, POLL_MS);
    return () => window.clearInterval(timer);
  }, [refreshState]);

  /*
   * What can make a fresh search return something the last one could not.
   *
   * F3 correctly stopped the 1200ms poll from re-issuing a search on every
   * progress tick, but keying `runSearch` on the request inputs alone left the
   * panel inert at exactly the moment the answer changes: when indexing reaches
   * a terminal state, or when the models become ready and lexical results could
   * become semantic ones. A first index that took ten minutes left an empty or
   * lexical-only result set on screen indefinitely, with no error to explain it.
   *
   * These three signals, deliberately:
   * - `models.ready`, because it changes what a search can match at all.
   * - whether indexing is in a terminal state, because that is when the corpus
   *   stops growing for the current job.
   * - the generation of the published index, because a corpus can change without
   *   the job status changing at all.
   *
   * Progress counters, download percentage and elapsed time are deliberately
   * excluded: they move constantly and never change what is findable.
   *
   * The published-index generation is the third signal, and it exists because the
   * first two could not see a republish. `IndexingState` exposes no revision and
   * no completion timestamp, so a `completed` -> `completed` change, or an
   * `idle` -> `idle` change in the corpus, used to be invisible to `getState`:
   * removing a folder, renaming a file or deleting one between two polls left the
   * same status, the same settings and the same models on both sides, and the
   * results on screen quietly stopped describing the library. The backend now
   * reports `corpusRevision`, agreed with the coordinator and owned there.
   *
   * Limitation, NOT worked around: the poll only runs while indexing is `running`
   * or the models are downloading. A corpus republished while the panel is fully
   * idle is therefore not observed until something else starts a poll. Closing
   * that would mean a permanently running poller, which is a new service rather
   * than a signal, so it is reported rather than built.
   */
  const indexingTerminal = appState
    ? appState.indexing.status === 'completed' || appState.indexing.status === 'error'
    : null;
  const availabilityKey = `${appState?.models.ready ?? false}:${indexingTerminal ?? 'boot'}`;

  const resultsPerGroup = appState?.settings.resultsPerGroup;
  // An index poll returns a new folders array every tick while changing nothing
  // the request depends on, so this list is keyed on content rather than on array
  // identity. Re-searching because a progress counter moved is the bug this avoids.
  const folderKey = (appState?.folders ?? [])
    .map((folder) => `${folder.id}:${folder.path}`)
    .join('|');
  // eslint-disable-next-line react-hooks/exhaustive-deps -- deliberate content key
  const folders = useMemo(() => appState?.folders ?? [], [folderKey]);

  const parsed = useMemo(() => parseQuery(query), [query]);

  const requestSeq = useRef(0);
  const previewSeq = useRef(0);
  const searchTimer = useRef<number | null>(null);

  const runSearch = useCallback(async () => {
    // The generation is bumped first, before any refusal, so a request that was
    // already in flight can never write into the panel after this one decided the
    // scope is unusable.
    const seq = requestSeq.current + 1;
    requestSeq.current = seq;
    const local = parseQuery(query);
    if (local.commandMode) {
      setResponse(null);
      setSearchError(null);
      return;
    }
    const resolved = resolveSearchRequest(local, {
      limit: resultsPerGroup,
      folders,
    });

    // A query the panel cannot honour is refused, not searched loosely. Sending it
    // without folderId would widen the scope to the whole library and show results
    // that do not belong to the folder the user asked for, so nothing is sent.
    const scopeRefused = resolved.errors.length > 0;
    if (scopeRefused) {
      setSearchError(resolved.errors.join(' '));
      setResponse(null);
      setSelectedId(null);
      setSearching(false);
      return;
    }

    setSearchError(null);
    setSearching(true);
    try {
      const next = await backend.search(resolved.request);
      if (requestSeq.current !== seq) return;
      setResponse(next);
      setSelectedId((current) => {
        if (current && next.results.some((result) => result.id === current)) return current;
        return next.results[0]?.id ?? null;
      });
    } catch (error) {
      if (requestSeq.current !== seq) return;
      setResponse(null);
      setSearchError(messageOf(error));
      setSelectedId(null);
    } finally {
      if (requestSeq.current === seq) setSearching(false);
    }
  }, [backend, folders, query, resultsPerGroup]);

  // Debounced search. An empty query still searches so the panel can show the
  // freshly indexed library instead of a dead field.
  useEffect(() => {
    if (searchTimer.current !== null) window.clearTimeout(searchTimer.current);
    searchTimer.current = window.setTimeout(() => {
      void runSearch();
    }, SEARCH_DEBOUNCE_MS);
    return () => {
      if (searchTimer.current !== null) window.clearTimeout(searchTimer.current);
    };
  }, [query, runSearch]);

  /*
   * One coalesced refresh when availability actually changes.
   *
   * A ref rather than state: this must not re-run the debounce effect or mint a
   * new `runSearch` identity, or the poll starts re-issuing searches per tick
   * and F3 regresses. The key is read from the latest state, so several polls
   * landing inside one transition still produce a single refresh.
   */
  const availabilityKeyRef = useRef(availabilityKey);
  /*
   * The published-index generation, the second and now the sharper signal.
   *
   * `IndexingState` carries no revision, and that limit is written up below. What
   * the panel could not see before was an index republished between two polls:
   * a folder removed, a file renamed, a rescan or a delete all leave `completed`
   * and the same settings on both sides of the change, so the old availability
   * key never moved and the results on screen silently stopped describing the
   * library. The backend now reports the generation of the published index, and
   * one distinct generation re-runs the current query once.
   *
   * `null` means "no usable revision has been observed yet", which is deliberately
   * not 0: an absent or malformed value is a backend that cannot speak yet, and
   * treating it as generation 0 would fire a spurious refresh. While it stays
   * `null` this signal is inert and the status-transition behaviour above is the
   * whole story, which is what a legacy fixture or mock backend gets.
   */
  const corpusRevisionRef = useRef<number | null>(null);
  useEffect(() => {
    if (appState === null) return;
    const previous = availabilityKeyRef.current;
    availabilityKeyRef.current = availabilityKey;

    // Only an unsigned safe integer is a generation. NaN, Infinity, a string, a
    // negative and a fractional value all carry no information, and comparing
    // any of them with `!==` on every poll is how this turns into a query loop.
    const raw = appState.corpusRevision;
    const revision =
      typeof raw === 'number' && Number.isSafeInteger(raw) && raw >= 0 ? raw : null;
    const previousRevision = corpusRevisionRef.current;
    corpusRevisionRef.current = revision;

    const availabilityChanged = previous !== availabilityKey && !previous.endsWith(':boot');
    // A lower number is not proof of an older corpus, so a restart reading is a
    // change like any other: refresh once, then settle. Nothing persists here.
    const revisionChanged = revision !== null && previousRevision !== null && revision !== previousRevision;
    if (!availabilityChanged && !revisionChanged) return;
    void runSearch();
  }, [appState, availabilityKey, runSearch]);

  const closePreview = useCallback(() => {
    // Bump the generation so an in-flight fetch cannot reopen a closed pane.
    previewSeq.current += 1;
    setPreview(null);
    setPreviewError(null);
    setPreviewLoading(false);
  }, []);

  const openPreview = useCallback(
    async (resultId: string) => {
      const seq = previewSeq.current + 1;
      previewSeq.current = seq;
      setPreviewLoading(true);
      setPreviewError(null);
      try {
        const payload = await backend.getPreview(resultId);
        if (previewSeq.current !== seq) return;
        setPreview(payload);
      } catch (error) {
        if (previewSeq.current !== seq) return;
        setPreview(null);
        setPreviewError(messageOf(error));
      } finally {
        if (previewSeq.current === seq) setPreviewLoading(false);
      }
    },
    [backend],
  );

  const togglePreview = useCallback(() => {
    if (preview) {
      closePreview();
      return;
    }
    if (selectedId) void openPreview(selectedId);
  }, [closePreview, openPreview, preview, selectedId]);

  const patchSettings = useCallback(
    async (patch: Partial<Settings>) => {
      setAppState((current) =>
        current ? { ...current, settings: { ...current.settings, ...patch } } : current,
      );
      try {
        const saved = await backend.updateSettings(patch);
        setAppState((current) => (current ? { ...current, settings: saved } : current));
      } catch (error) {
        notify(messageOf(error), 'error');
        await refreshState();
      }
    },
    [backend, notify, refreshState],
  );

  const toggleBackpackVisible = useCallback(() => {
    const next = !(appState?.settings.backpackEnabled ?? true);
    // Routed through patchSettings so a later get_state refresh cannot discard it.
    void patchSettings({ backpackEnabled: next });
  }, [appState?.settings.backpackEnabled, patchSettings]);

  const addFoldersViaPicker = useCallback(async () => {
    try {
      const picked = await backend.pickFolders();
      if (picked.cancelled) return;
      const next = await backend.addFolders(picked.paths);
      setAppState(next);
      notify(`Indexing ${picked.paths.length} folder${picked.paths.length === 1 ? '' : 's'}.`);
    } catch (error) {
      notify(messageOf(error), 'error');
    }
  }, [backend, notify]);

  const removeFolder = useCallback(
    async (folderId: string) => {
      try {
        setAppState(await backend.removeFolder(folderId));
      } catch (error) {
        notify(messageOf(error), 'error');
      }
    },
    [backend, notify],
  );

  const pauseIndexing = useCallback(async () => {
    try {
      setAppState(await backend.pauseIndexing());
    } catch (error) {
      notify(messageOf(error), 'error');
    }
  }, [backend, notify]);

  const resumeIndexing = useCallback(async () => {
    try {
      setAppState(await backend.resumeIndexing());
    } catch (error) {
      notify(messageOf(error), 'error');
    }
  }, [backend, notify]);

  const prepareModels = useCallback(async () => {
    setNotice({ message: 'Preparing models.', tone: 'info' });
    try {
      const status = await backend.prepareModels();
      await refreshState();
      notify(
        status.ready ? 'Models prepared.' : status.message || 'Model preparation did not finish.',
        status.ready ? 'info' : 'error',
      );
    } catch (error) {
      notify(messageOf(error), 'error');
    }
  }, [backend, notify, refreshState]);

  const runAction = useCallback(
    async (action: 'open' | 'reveal' | 'copy-path' | 'remove-index', resultId: string) => {
      try {
        switch (action) {
          case 'open':
            await backend.openFile(resultId);
            break;
          case 'reveal':
            await backend.revealFile(resultId);
            break;
          case 'copy-path':
            await backend.copyPath(resultId);
            notify('Path copied.');
            break;
          case 'remove-index':
            notify('Removing from the index is not part of this build yet.', 'error');
            break;
        }
      } catch (error) {
        notify(messageOf(error), 'error');
      }
    },
    [backend, notify],
  );

  const renameFile = useCallback(
    async (resultId: string, newName: string) => {
      try {
        await backend.renameFile(resultId, newName);
        setRenamingId(null);
        notify('Renamed.');
        await runSearch();
      } catch (error) {
        notify(messageOf(error), 'error');
      }
    },
    [backend, notify, runSearch],
  );

  const addToBackpack = useCallback((result: SearchResult) => {
    setBackpack((current) => {
      if (current.some((entry) => entry.id === result.id)) return current;
      const entry: BackpackEntry = {
        id: result.id,
        name: result.name,
        path: result.path,
        kind: result.kind,
      };
      if (result.thumbnailUrl) entry.thumbnailUrl = result.thumbnailUrl;
      return [...current, entry];
    });
  }, []);

  const removeFromBackpack = useCallback((resultId: string) => {
    setBackpack((current) => current.filter((entry) => entry.id !== resultId));
  }, []);

  const dismissNotice = useCallback(() => setNotice(null), []);

  const clearBackpack = useCallback(() => setBackpack([]), []);

  const commandHost = useMemo<CommandHost>(
    () => ({
      backend,
      state: appState ?? {
        folders: [],
        indexing: {
          status: 'idle',
          processed: 0,
          total: 0,
          elapsedSeconds: 0,
          filesPerSecond: 0,
          errors: [],
        },
        models: { ready: false, downloading: false, progress: 0, message: '' },
        settings: {
          theme: 'system',
          reducedMotion: false,
          indexingMode: 'watch',
          backpackEnabled: true,
          peopleEnabled: false,
          resultsPerGroup: 12,
        },
        errors: [],
      },
      notify,
      clearQuery: () => {
        setQuery('');
        setCaret(0);
      },
      setQuery: (text) => setQuery(text),
      runSearch: () => {
        void runSearch();
      },
      openSettings: () => setSurface('settings'),
      openIndexing: () => setSurface('indexing'),
      toggleBackpack: toggleBackpackVisible,
      setBackpackVisible: (visible) => {
        void patchSettings({ backpackEnabled: visible });
      },
      togglePreview,
      setPreviewOpen: (open) => {
        if (!open) closePreview();
        else if (selectedId) void openPreview(selectedId);
      },
      closePanel: () => setPanelOpen(false),
      setTheme: (theme: ThemeMode) => patchSettings({ theme }),
      setReducedMotion: (reduced: boolean) => patchSettings({ reducedMotion: reduced }),
      setPeopleEnabled: (enabled: boolean) => patchSettings({ peopleEnabled: enabled }),
      setIndexingMode: (mode: 'watch' | 'manual') => patchSettings({ indexingMode: mode }),
      refreshState: async () => {
        await refreshState();
      },
      addFoldersViaPicker,
      applyState: (state: AppState) => setAppState(state),
      backendSupportsPeople: () => PEOPLE_SEARCH_AVAILABLE,
    }),
    [
      addFoldersViaPicker,
      appState,
      backend,
      closePreview,
      notify,
      openPreview,
      patchSettings,
      refreshState,
      runSearch,
      selectedId,
      toggleBackpackVisible,
      togglePreview,
    ],
  );

  const synthetic = backend.synthetic;

  return {
    backend,
    synthetic,
    peopleSearchAvailable: PEOPLE_SEARCH_AVAILABLE,
    appState,
    bootError,
    query,
    setQuery,
    caret,
    setCaret,
    parsed,
    response,
    searchError,
    searching,
    selectedId,
    setSelectedId,
    focus,
    setFocus,
    surface,
    setSurface,
    preview,
    previewError,
    previewLoading,
    panelOpen,
    setPanelOpen,
    backpack,
    addToBackpack,
    removeFromBackpack,
    clearBackpack,
    notice,
    notify,
    dismissNotice,
    renamingId,
    setRenamingId,
    runSearch,
    runAction,
    renameFile,
    openPreview,
    closePreview,
    togglePreview,
    refreshState,
    addFoldersViaPicker,
    removeFolder,
    pauseIndexing,
    resumeIndexing,
    prepareModels,
    patchSettings,
    toggleBackpackVisible,
    commandHost,
  };
}

export type PanelController = ReturnType<typeof usePanel>;