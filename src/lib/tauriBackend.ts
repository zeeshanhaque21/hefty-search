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

  // KNOWN GAP, backend-owned. `commands::update_settings` deserializes a FULL
  // `Settings` struct with no per-field `#[serde(default)]`, so any partial
  // update is rejected at the argument parser before the handler runs. Proved
  // natively: "missing field `reducedMotion`". See
  // .local/frontend-ipc/handoff.json.
  //
  // Deliberately NOT worked around with get_state + full merge on the frontend:
  // that races the backend's authoritative settings and can silently drop a
  // concurrent change. The correct fix is a typed partial patch applied
  // atomically under the lock that owns settings, on the backend.
  //
  // The adapter still forwards the partial unchanged: that is the shape the
  // backend patch will accept, and it keeps the gap visible rather than
  // half-masking it.
  updateSettings: async (settings: Partial<Settings>) => {
    const state = await call<AppState>('update_settings', { settings });
    return state.settings;
  },
};