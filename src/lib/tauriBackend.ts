/**
 * Real desktop adapter. Every call goes to a snake_case Tauri command and every
 * argument object uses camelCase keys, per docs/CONTRACTS.md.
 */

import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';

import type {
  AppState,
  ModelStatus,
  PreviewPayload,
  SearchRequest,
  SearchResponse,
  Settings,
} from './types';
import { BackendError } from './types';
import type { Backend, ImageSearchRequest, PickFolderOutcome } from './backend';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

/**
 * Normalizes anything a command can throw into a message the user can act on.
 * Rust errors arrive as strings; anything else is JSON-stringified rather than
 * shown as "[object Object]".
 */
function describe(error: unknown): string {
  if (typeof error === 'string') return error;
  if (error instanceof Error) return error.message;
  try {
    return JSON.stringify(error);
  } catch {
    return String(error);
  }
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return (await invoke(command, args ?? {})) as T;
  } catch (error) {
    throw new BackendError(command, describe(error));
  }
}

export const tauriBackend: Backend = {
  id: 'tauri',
  synthetic: false,

  getState: () => call<AppState>('get_state'),
  addFolders: (paths) => call<AppState>('add_folders', { paths }),
  removeFolder: (folderId) => call<AppState>('remove_folder', { folderId }),

  async pickFolders(): Promise<PickFolderOutcome> {
    try {
      const picked = await open({ directory: true, multiple: true, title: 'Add folders to search' });
      if (picked === null) return { paths: [], cancelled: true };
      const paths = Array.isArray(picked) ? picked : [picked];
      return { paths, cancelled: paths.length === 0 };
    } catch (error) {
      throw new BackendError('pick_folders', describe(error));
    }
  },

  // The envelope is load-bearing, not cosmetic. `commands::search` takes a
  // NAMED `query: SearchQuery` parameter, so a spread payload would hand the
  // bare query string to the argument parser and fail with "invalid type:
  // string, expected struct SearchQuery". Proved natively in
  // .local/frontend-ipc/probe.
  search: (request: SearchRequest) => call<SearchResponse>('search', { query: request }),
  pauseIndexing: () => call<AppState>('pause_indexing'),
  resumeIndexing: () => call<AppState>('resume_indexing'),

  getPreview: (resultId) => call<PreviewPayload>('get_preview', { resultId }),
  openFile: async (resultId) => {
    await call<null>('open_file', { resultId });
  },
  revealFile: async (resultId) => {
    await call<null>('reveal_file', { resultId });
  },
  copyPath: async (resultId) => {
    await call<null>('copy_path', { resultId });
  },
  renameFile: async (resultId, newName) => {
    await call<null>('rename_file', { resultId, newName });
  },

  // Same named-parameter rule as `search`: `commands::image_search` takes
  // `request: ImageSearchQuery`.
  imageSearch: (request: ImageSearchRequest) => call<SearchResponse>('image_search', { request }),

  getModelStatus: () => call<ModelStatus>('get_model_status'),
  prepareModels: () => call<ModelStatus>('prepare_models'),

  // `commands::update_settings` takes a typed `SettingsPatch` whose fields are
  // all optional, so the partial is forwarded unchanged and the backend preserves
  // every omitted value under the lock that owns settings. Proven natively
  // against the real command wrappers in
  // scripts/verification/ipc-probe/tests/transport.rs; see the frontend half of
  // that contract in tests/ui/tauriBackend.test.ts.
  //
  // This deliberately does NOT fetch `get_state` and re-send a full object to
  // patch one field: that would race the backend's authoritative settings and
  // could silently drop a concurrent change.
  updateSettings: async (settings: Partial<Settings>) => {
    const state = await call<AppState>('update_settings', { settings });
    return state.settings;
  },
};