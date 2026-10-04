/**
 * Single seam between the UI and the desktop backend.
 *
 * The UI never imports `@tauri-apps/api` directly; it talks to this interface so
 * unit tests can drive a labelled fixture adapter without a native runtime.
 */

import type {
  AppState,
  ModelStatus,
  PreviewPayload,
  SearchRequest,
  SearchResponse,
  Settings,
} from './types';

export interface PickFolderOutcome {
  /** Paths from the native picker, or an empty list when the user cancelled. */
  paths: string[];
  cancelled: boolean;
}

export interface ImageSearchRequest {
  /** Absolute path of an explicitly chosen image. */
  imagePath?: string;
  /** Set when the backend captured the screen itself. */
  screenCapture?: boolean;
  query?: string;
  limit?: number;
}

export interface Backend {
  readonly id: 'tauri' | 'fixture';
  /** True when results are synthetic and must be labelled as such in the UI. */
  readonly synthetic: boolean;
  getState(): Promise<AppState>;
  addFolders(paths: string[]): Promise<AppState>;
  removeFolder(folderId: string): Promise<AppState>;
  pickFolders(): Promise<PickFolderOutcome>;
  search(request: SearchRequest): Promise<SearchResponse>;
  pauseIndexing(): Promise<AppState>;
  resumeIndexing(): Promise<AppState>;
  getPreview(resultId: string): Promise<PreviewPayload>;
  openFile(resultId: string): Promise<void>;
  revealFile(resultId: string): Promise<void>;
  copyPath(resultId: string): Promise<void>;
  renameFile(resultId: string, newName: string): Promise<void>;
  imageSearch(request: ImageSearchRequest): Promise<SearchResponse>;
  getModelStatus(): Promise<ModelStatus>;
  prepareModels(): Promise<ModelStatus>;
  updateSettings(settings: Partial<Settings>): Promise<Settings>;
}

/**
 * The UI learns about indexing and model progress by polling `getState`. No push
 * event names are assumed, so the backend is free to evolve without breaking the
 * panel.
 */