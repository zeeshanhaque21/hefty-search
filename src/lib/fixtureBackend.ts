/**
 * Development and test adapter.
 *
 * It answers from the synthetic fixtures in `fixtures.ts`. It is never selected
 * inside the Tauri runtime, and the panel shows a permanent "synthetic data"
 * badge whenever it is active so a fixture result can never be mistaken for a
 * real indexed file.
 */

import type { Backend, ImageSearchRequest, PickFolderOutcome } from './backend';
import { BackendError } from './types';
import type {
  AppState,
  FileKind,
  ModelStatus,
  PreviewPayload,
  SearchRequest,
  SearchResponse,
  SearchResult,
  Settings,
} from './types';
import { FIXTURE_FOLDER_ID, FIXTURE_RESULTS, fixtureWords } from './fixtures';

export const DEFAULT_SETTINGS: Settings = {
  theme: 'system',
  reducedMotion: false,
  indexingMode: 'watch',
  backpackEnabled: true,
  peopleEnabled: false,
  resultsPerGroup: 12,
};

export function emptyAppState(): AppState {
  return {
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
    settings: { ...DEFAULT_SETTINGS },
    errors: [],
  };
}

function cloneSettings(settings: Settings): Settings {
  return { ...settings };
}

/**
 * Deterministic ranking so tests can assert on ordering without a real index.
 * Score is a ranking value, never presented as a probability.
 */
export function scoreFixture(result: SearchResult, terms: string[]): number {
  const haystack = `${result.name} ${result.snippet} ${fixtureWords(result).join(' ')}`.toLowerCase();
  let score = result.score;
  for (const term of terms) {
    if (haystack.includes(term)) score += 0.08;
  }
  return Math.min(0.99, score);
}

function matchesKind(result: SearchResult, kind?: FileKind): boolean {
  return !kind || result.kind === kind;
}

function matchesFolder(result: SearchResult, folderId?: string): boolean {
  return !folderId || result.folderId === folderId;
}

function matchesDate(result: SearchResult, dateFrom?: string, dateTo?: string): boolean {
  const at = result.modifiedAt ? Date.parse(result.modifiedAt) : Number.NaN;
  if (Number.isNaN(at)) return !dateFrom && !dateTo;
  if (dateFrom && at < Date.parse(dateFrom)) return false;
  if (dateTo && at >= Date.parse(dateTo)) return false;
  return true;
}

export function filterFixtures(
  request: SearchRequest,
  pool: readonly SearchResult[] = FIXTURE_RESULTS,
): SearchResponse {
  const terms = request.query
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean);

  const scored = pool
    .filter((result) => matchesKind(result, request.kind))
    .filter((result) => matchesFolder(result, request.folderId))
    .filter((result) => matchesDate(result, request.dateFrom, request.dateTo))
    .map((result) => ({ result, score: terms.length ? scoreFixture(result, terms) : result.score }))
    .filter((entry) => terms.length === 0 || entry.score > resultFloor(entry.result.score));

  const sort = request.sort ?? 'relevance';
  scored.sort((a, b) => {
    switch (sort) {
      case 'newest':
        return (Date.parse(b.result.modifiedAt ?? '') || 0) - (Date.parse(a.result.modifiedAt ?? '') || 0);
      case 'oldest':
        return (Date.parse(a.result.modifiedAt ?? '') || 0) - (Date.parse(b.result.modifiedAt ?? '') || 0);
      case 'name':
        return a.result.name.localeCompare(b.result.name);
      default:
        return b.score - a.score;
    }
  });

  const offset = request.offset ?? 0;
  const limit = request.limit ?? scored.length;
  return {
    query: request.query,
    results: scored.slice(offset, offset + limit).map((entry) => ({ ...entry.result, score: entry.score })),
    total: scored.length,
    semanticReady: true,
    warnings: [],
  };
}

/** A hit must beat the fixture's own baseline relevance to be returned at all. */
function resultFloor(baseline: number): number {
  return baseline - 0.07;
}

export function createFixtureBackend(overrides: Partial<Backend> = {}): Backend {
  let state: AppState = {
    ...emptyAppState(),
    folders: [
      {
        id: FIXTURE_FOLDER_ID,
        path: '/fixtures',
        fileCount: FIXTURE_RESULTS.length,
        status: 'ready',
      },
    ],
  };

  const withSettings = (settings: Partial<Settings>): Settings =>
    cloneSettings({ ...state.settings, ...settings });

  const getState = async (): Promise<AppState> => ({
    ...state,
    settings: cloneSettings(state.settings),
    folders: [...state.folders],
  });

  const backend: Backend = {
    id: 'fixture',
    synthetic: true,

    getState,

    async addFolders(paths) {
      state = {
        ...state,
        folders: [
          ...state.folders,
          ...paths.map((path, index) => ({
            id: `fixture-added-${index}-${path}`,
            path,
            fileCount: 0,
            status: 'pending' as const,
          })),
        ],
      };
      return getState();
    },

    async removeFolder(folderId) {
      state = { ...state, folders: state.folders.filter((folder) => folder.id !== folderId) };
      return getState();
    },

    async pickFolders(): Promise<PickFolderOutcome> {
      throw new BackendError('pick_folders', 'Folder picking needs the desktop runtime.');
    },

    async search(request) {
      return filterFixtures(request);
    },

    async pauseIndexing() {
      state = {
        ...state,
        indexing: { ...state.indexing, status: 'paused' },
      };
      return getState();
    },

    async resumeIndexing() {
      state = {
        ...state,
        indexing: { ...state.indexing, status: 'running' },
      };
      return getState();
    },

    async getPreview(resultId) {
      const result = FIXTURE_RESULTS.find((entry) => entry.id === resultId);
      if (!result) throw new BackendError('get_preview', `No indexed record for ${resultId}.`);
      const preview: PreviewPayload = {
        id: result.id,
        path: result.path,
        name: result.name,
        kind: result.kind,
        modifiedAt: result.modifiedAt,
        sizeBytes: result.sizeBytes,
        localUrl: result.thumbnailUrl,
        text: result.snippet,
        textKind: result.kind === 'document' ? 'text' : 'none',
        details: [
          { label: 'Kind', value: result.kind },
          { label: 'Match', value: result.matchType },
          { label: 'Indexed id', value: result.id },
        ],
      };
      return preview;
    },

    async openFile() {},
    async revealFile() {},
    async copyPath() {},
    async renameFile() {},

    async imageSearch(request: ImageSearchRequest) {
      return filterFixtures({ query: request.query ?? '', limit: request.limit });
    },

    async getModelStatus(): Promise<ModelStatus> {
      return state.models;
    },

    async prepareModels() {
      state = {
        ...state,
        models: {
          ready: true,
          downloading: false,
          progress: 1,
          message: 'Models already prepared in the fixture.',
        },
      };
      return state.models;
    },

    async updateSettings(settings) {
      state = { ...state, settings: withSettings(settings) };
      return cloneSettings(state.settings);
    },

    ...overrides,
  };

  return backend;
}