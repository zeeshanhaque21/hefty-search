/**
 * Wire types for the Tauri backend, mirroring docs/CONTRACTS.md.
 *
 * Command names are snake_case. Every JSON field is camelCase. Every failure the
 * backend produces must arrive as a string the UI can show verbatim to the user.
 */

export type FileKind = 'photo' | 'video' | 'audio' | 'document';

export const FILE_KINDS: readonly FileKind[] = ['photo', 'video', 'audio', 'document'] as const;

/** How a result matched. `score` is a ranking value, not a probability. */
export type MatchType = 'semantic' | 'lexical' | 'ocr' | 'filename' | 'mixed';

export type SortMode = 'relevance' | 'newest' | 'oldest' | 'name';

export const SORT_MODES: readonly SortMode[] = ['relevance', 'newest', 'oldest', 'name'] as const;

export interface SearchResult {
  id: string;
  path: string;
  name: string;
  kind: FileKind;
  score: number;
  matchType: MatchType;
  snippet: string;
  thumbnailUrl?: string;
  /** Offset inside a media file where the hit landed, when known. */
  timestampSeconds?: number;
  folderId?: string;
  sizeBytes?: number;
  modifiedAt?: string;
}

export interface SearchResponse {
  query: string;
  results: SearchResult[];
  total: number;
  /** False when the backend answered without the semantic models. Never faked. */
  semanticReady: boolean;
  warnings: string[];
}

export interface SearchRequest {
  query: string;
  kind?: FileKind;
  sort?: SortMode;
  folderId?: string;
  /** Inclusive ISO-8601 lower bound on file modification time. */
  dateFrom?: string;
  /** Exclusive ISO-8601 upper bound on file modification time. */
  dateTo?: string;
  limit?: number;
  offset?: number;
}

export type IndexingStatus = 'idle' | 'running' | 'paused' | 'completed' | 'error';

export interface IndexingState {
  status: IndexingStatus;
  processed: number;
  total: number;
  currentFile?: string;
  elapsedSeconds: number;
  filesPerSecond: number;
  errors: string[];
}

export type FolderStatus = 'pending' | 'indexing' | 'ready' | 'error' | 'unavailable';

export interface FolderSummary {
  id: string;
  path: string;
  fileCount: number;
  status: FolderStatus;
  lastError?: string;
}

export interface ModelStatus {
  ready: boolean;
  downloading: boolean;
  /** 0..1 */
  progress: number;
  /** Human readable, actionable. Empty string when there is nothing to say. */
  message: string;
}

export type ThemeMode = 'light' | 'dark' | 'system';
export type IndexingMode = 'watch' | 'manual';

export interface Settings {
  theme: ThemeMode;
  reducedMotion: boolean;
  indexingMode: IndexingMode;
  /** Show the Backpack shelf in the panel. */
  backpackEnabled: boolean;
  /**
   * Opt-in only. People search needs backend support; until then the UI must say
   * so rather than imply it works.
   */
  peopleEnabled: boolean;
  /** Results requested per kind group. */
  resultsPerGroup: number;
}

export interface AppState {
  folders: FolderSummary[];
  indexing: IndexingState;
  models: ModelStatus;
  settings: Settings;
  errors: string[];
  /**
   * Generation of the PUBLISHED search index, as an unsigned JSON number.
   *
   * The backend increments it only when a refresh has successfully replaced the
   * published index after loading the encrypted store. It is what tells the panel
   * the corpus it is showing has been superseded: a removal, a rename, a rescan
   * or a delete can complete entirely between two polls, leaving the status, the
   * settings and the models identical either side of it.
   *
   * Deliberately NOT a persistent global clock, NOT a file mtime, NOT a readiness
   * flag and NOT a watcher. Monotonic within one backend process; a restart may
   * report a lower number, which the panel treats as one more change rather than
   * as a reason to distrust the ordering.
   *
   * Optional so a legacy fixture or a mock backend that omits it keeps working: an
   * absent value carries no information and the panel falls back to its existing
   * status-transition behaviour. It is never coerced to 0.
   */
  corpusRevision?: number;
}

export type PreviewTextKind = 'none' | 'text' | 'partial';

export interface PreviewPayload {
  id: string;
  path: string;
  name: string;
  kind: FileKind;
  mimeType?: string;
  sizeBytes?: number;
  modifiedAt?: string;
  createdAt?: string;
  width?: number;
  height?: number;
  durationSeconds?: number;
  pageCount?: number;
  /** Extracted or OCR text, bounded by the backend. */
  text?: string;
  textKind?: PreviewTextKind;
  /** Authorized local asset/protocol URL for media playback. */
  localUrl?: string;
  /**
   * Offset inside the media file where this hit's utterance starts, when the
   * occurrence recorded one. `0` is a real position and is distinct from
   * absent: an audio hit with no offset must not be seeked, an audio hit at the
   * start of the file must be.
   */
  timestampSeconds?: number;
  /**
   * Sealed JPEG frame for the occurrence, re-encoded at read time and bounded by
   * the backend. Video only, and vetted as an image in its own right, so it can
   * never carry HTML or a media protocol URL into a poster.
   */
  thumbnailUrl?: string;
  truncated?: boolean;
  /** Extra backend-provided key/value rows, already user-safe. */
  details?: Array<{ label: string; value: string }>;
}

/** One backend call the UI cannot recover from without an explanation. */
export class BackendError extends Error {
  readonly command: string;

  constructor(command: string, message: string) {
    super(message);
    this.name = 'BackendError';
    this.command = command;
  }
}