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
    // The fixture corpus is fixed and synthetic, so its published generation is a
    // constant 0. Nothing here mimics a republishing indexer: there is no hidden
    // fallback that advances this field on its own.
    corpusRevision: 0,
  };
}

function cloneSettings(settings: Settings): Settings {
  return { ...settings };
}

/** Everything a fixture can be matched on: file name, snippet, vocabulary. */
function haystack(result: SearchResult): string {
  return `${result.name} ${result.snippet} ${fixtureWords(result).join(' ')}`.toLowerCase();
}

/**
 * Deterministic ranking so tests can assert on ordering without a real index.
 * Score is a ranking value, never presented as a probability.
 */
export function scoreFixture(result: SearchResult, terms: string[]): number {
  if (terms.length === 0) return result.score;
  const hay = haystack(result);
  const matched = terms.filter((term) => hay.includes(term)).length;
  return Math.min(0.99, result.score + 0.08 * matched);
}

/** How many query terms a fixture actually matched. */
function matchCount(result: SearchResult, terms: string[]): number {
  if (terms.length === 0) return 1;
  const hay = haystack(result);
  return terms.filter((term) => hay.includes(term)).length;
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

/**
 * Real media for two synthetic results, so a browser can exercise the real
 * `<audio>`/`<video>` path against real bytes.
 *
 * This is a development and test seam, not a runtime feature. It is off unless
 * the page was opened with `?fixtureMedia=1`, it only ever points at files that
 * already exist in this repository's `.local/media-fixture/`, and it invents
 * nothing: the offset is the one the synthetic index already carried, the
 * duration is left to the browser to report from the file itself, and no
 * transcript is fabricated. Without the flag the fixture backend answers with
 * metadata only, which is what a fresh checkout shows.
 *
 * The native path never reaches this file: inside the Tauri runtime the real
 * adapter is selected instead, and it hands back the `hefty-media` URL.
 */
const MEDIA_FIXTURE_FILES: Record<string, { file: string; poster?: string }> = {
  'fixture-7': { file: 'clip-001.mp4', poster: 'ui-media-preview/frame-7.5s.jpg' },
  'fixture-8': { file: 'audio-001.wav' },
};

function mediaFixtureEnabled(): boolean {
  if (typeof window === 'undefined') return false;
  return new URLSearchParams(window.location.search).get('fixtureMedia') === '1';
}

/** An origin-qualified loopback URL for a file that ships with this repository. */
function mediaFixtureUrl(relative: string): string {
  const origin = typeof window === 'undefined' ? '' : window.location.origin;
  return `${origin}/.local/${relative}`;
}

function mediaFixtureFor(resultId: string): { localUrl: string; thumbnailUrl?: string } | null {
  if (!mediaFixtureEnabled()) return null;
  const entry = MEDIA_FIXTURE_FILES[resultId];
  if (!entry) return null;
  return {
    localUrl: mediaFixtureUrl(`media-fixture/${entry.file}`),
    ...(entry.poster ? { thumbnailUrl: mediaFixtureUrl(entry.poster) } : {}),
  };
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
    .map((result) => ({ result, score: scoreFixture(result, terms), matched: matchCount(result, terms) }))
    .filter((entry) => entry.matched > 0);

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
      // A synthetic image is not playable media, so `thumbnailUrl` is only used
      // as a source for kinds that cannot play one. With the opt-in media seam a
      // video or audio result gets the real file instead, plus the sealed frame.
      const real = mediaFixtureFor(resultId);
      const preview: PreviewPayload = {
        id: result.id,
        path: result.path,
        name: result.name,
        kind: result.kind,
        modifiedAt: result.modifiedAt,
        sizeBytes: result.sizeBytes,
        localUrl: real?.localUrl ?? result.thumbnailUrl,
        text: result.snippet,
        textKind: result.kind === 'document' ? 'text' : 'none',
        details: [
          { label: 'Match', value: result.matchType },
          { label: 'Indexed id', value: result.id },
        ],
      };
      if (result.timestampSeconds !== undefined) preview.timestampSeconds = result.timestampSeconds;
      if (real?.thumbnailUrl) preview.thumbnailUrl = real.thumbnailUrl;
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