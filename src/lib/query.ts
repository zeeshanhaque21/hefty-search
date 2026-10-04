/**
 * Query parsing for the search field.
 *
 * Filter tokens are `key:value`, separated by spaces, and are stripped out of
 * the free text before the backend sees it. Unrecognised tokens are reported
 * rather than silently searched for, so a typo never turns into a plausible
 * looking wrong answer.
 */

import type { FileKind, SearchRequest, SortMode } from './types';
import { FILE_KINDS, SORT_MODES } from './types';

export interface QueryFilter {
  kind?: FileKind;
  sort?: SortMode;
  folderId?: string;
  folderTerm?: string;
  dateFrom?: string;
  dateTo?: string;
  limit?: number;
}

export interface ParsedQuery {
  /** Free text with every recognized filter token removed. */
  text: string;
  /** The raw text with a caret-free span for the recognized token region. */
  raw: string;
  filters: QueryFilter;
  /** `kind:pho` style tokens that never got committed. */
  errors: string[];
  /** True when the text starts with `/`, so the panel shows the command list. */
  commandMode: boolean;
}

const KIND_ALIASES: Record<string, FileKind> = {
  photo: 'photo',
  photos: 'photo',
  pic: 'photo',
  pics: 'photo',
  image: 'photo',
  images: 'photo',
  picture: 'photo',
  pictures: 'photo',
  video: 'video',
  videos: 'video',
  movie: 'video',
  movies: 'video',
  clip: 'video',
  clips: 'video',
  audio: 'audio',
  audios: 'audio',
  sound: 'audio',
  sounds: 'audio',
  voice: 'audio',
  memo: 'audio',
  memos: 'audio',
  music: 'audio',
  song: 'audio',
  songs: 'audio',
  doc: 'document',
  docs: 'document',
  document: 'document',
  documents: 'document',
  pdf: 'document',
  pdfs: 'document',
  file: 'document',
  files: 'document',
};

const SORT_ALIASES: Record<string, SortMode> = {
  relevance: 'relevance',
  best: 'relevance',
  score: 'relevance',
  newest: 'newest',
  new: 'newest',
  recent: 'newest',
  latest: 'newest',
  oldest: 'oldest',
  old: 'oldest',
  first: 'oldest',
  name: 'name',
  filename: 'name',
  alpha: 'name',
  alphabetical: 'name',
};

const RELATIVE_WINDOWS: Record<string, number> = {
  d: 86_400_000,
  w: 7 * 86_400_000,
  m: 30 * 86_400_000,
  y: 365 * 86_400_000,
};

const KIND_ALIAS_LIST = Object.keys(KIND_ALIASES).sort((a, b) => b.length - a.length);

/** Kind prefix completions for `type:<typed>`. */
export function completeKindKind(prefix: string): FileKind[] {
  const needle = prefix.toLowerCase();
  const seen = new Set<FileKind>();
  const out: FileKind[] = [];
  for (const alias of KIND_ALIAS_LIST) {
    if (!alias.startsWith(needle)) continue;
    const kind = KIND_ALIASES[alias];
    if (kind && !seen.has(kind)) {
      seen.add(kind);
      out.push(kind);
    }
  }
  return out;
}

export function resolveKindAlias(value: string): FileKind | null {
  return KIND_ALIASES[value.toLowerCase()] ?? null;
}

/** Active `type:`/`kind:` token at the caret, if any. */
export function activeKindToken(text: string, caret: number): { key: string; value: string } | null {
  const before = text.slice(0, caret);
  const match = before.match(/(?:^|\s)(type|kind):([^\s]*)$/i);
  if (!match) return null;
  return { key: (match[1] ?? 'type').toLowerCase(), value: match[2] ?? '' };
}

/**
 * Rewrites an uncommitted `type:` token to its completed form. Returns null when
 * nothing should change.
 */
export function applyKindCompletion(text: string, caret: number, kind: FileKind): { text: string; caret: number } | null {
  const token = activeKindToken(text, caret);
  if (!token) return null;
  const start = caret - token.value.length;
  const next = `${text.slice(0, start)}${kind}${text.slice(caret)}`;
  return { text: next, caret: start + kind.length };
}

function parseDate(value: string, now: number): string | null {
  const lower = value.toLowerCase();
  const relative = lower.match(/^(\d+)\s*([dwmy])$/);
  if (relative) {
    const amount = Number(relative[1]);
    const unit = relative[2] as keyof typeof RELATIVE_WINDOWS;
    const span = RELATIVE_WINDOWS[unit];
    if (!Number.isFinite(amount) || !span) return null;
    return new Date(now - amount * span).toISOString();
  }
  const day = lower.match(/^(\d{4})-(\d{2})-(\d{2})$/);
  if (day) {
    const iso = `${day[1]}-${day[2]}-${day[3]}`;
    return Number.isNaN(Date.parse(`${iso}T00:00:00Z`)) ? null : `${iso}T00:00:00.000Z`;
  }
  const month = lower.match(/^(\d{4})-(\d{2})$/);
  if (month) {
    const iso = `${month[1]}-${month[2]}-01`;
    return Number.isNaN(Date.parse(`${iso}T00:00:00Z`)) ? null : `${iso}T00:00:00.000Z`;
  }
  const year = lower.match(/^(\d{4})$/);
  if (year) {
    const iso = `${year[1]}-01-01`;
    return Number.isNaN(Date.parse(`${iso}T00:00:00Z`)) ? null : `${iso}T00:00:00.000Z`;
  }
  const parsed = Date.parse(value);
  if (Number.isNaN(parsed)) return null;
  return new Date(parsed).toISOString();
}

/** End of the month that starts at `iso`, exclusive upper bound. */
function endOfMonthIso(iso: string): string | null {
  const at = Date.parse(iso);
  if (Number.isNaN(at)) return null;
  const date = new Date(at);
  return new Date(Date.UTC(date.getUTCFullYear(), date.getUTCMonth() + 1, 1)).toISOString();
}

export function parseQuery(raw: string, options: { now?: number; folderId?: string } = {}): ParsedQuery {
  const now = options.now ?? Date.now();
  const filters: QueryFilter = {};
  const errors: string[] = [];
  const kept: string[] = [];

  for (const token of raw.split(/\s+/)) {
    if (!token) continue;
    const match = token.match(/^([a-zA-Z]+):(.*)$/);
    if (!match) {
      kept.push(token);
      continue;
    }
    const key = (match[1] ?? '').toLowerCase();
    const value = match[2] ?? '';
    switch (key) {
      case 'type':
      case 'kind': {
        const kind = resolveKindAlias(value);
        if (kind) filters.kind = kind;
        else errors.push(`Unknown type "${value}". Try ${FILE_KINDS.join(', ')}.`);
        break;
      }
      case 'sort': {
        const sort = SORT_ALIASES[value.toLowerCase()];
        if (sort) filters.sort = sort;
        else errors.push(`Unknown sort "${value}". Try ${SORT_MODES.join(', ')}.`);
        break;
      }
      case 'in':
      case 'folder': {
        if (value) {
          filters.folderTerm = value;
          filters.folderId = options.folderId;
        } else {
          errors.push('in: needs a folder name or id.');
        }
        break;
      }
      case 'after':
      case 'since': {
        const iso = parseDate(value, now);
        if (iso) filters.dateFrom = iso;
        else errors.push(`Could not read the date "${value}". Use 2026-01-31, 2026-01 or 30d.`);
        break;
      }
      case 'before':
      case 'until': {
        const iso = parseDate(value, now);
        if (iso) filters.dateTo = (value.includes('-') && value.length <= 7 ? endOfMonthIso(iso) : null) ?? iso;
        else errors.push(`Could not read the date "${value}". Use 2026-01-31, 2026-01 or 30d.`);
        break;
      }
      case 'limit': {
        const amount = Number.parseInt(value, 10);
        if (Number.isFinite(amount) && amount > 0 && amount <= 500) filters.limit = amount;
        else errors.push(`limit: needs a number from 1 to 500.`);
        break;
      }
      default: {
        // Anything else containing a colon is treated as ordinary text so
        // searches for times or URLs still work.
        kept.push(token);
      }
    }
  }

  return {
    raw,
    text: kept.join(' '),
    filters,
    errors,
    commandMode: raw.trimStart().startsWith('/'),
  };
}

/**
 * Turns the parsed query into the backend request. `extra` supplies defaults
 * such as the configured per-kind limit; an explicit `limit:` token wins.
 */
export function toSearchRequest(parsed: ParsedQuery, extra: Partial<SearchRequest> = {}): SearchRequest {
  const filters = parsed.filters;
  const request: SearchRequest = { ...extra, query: parsed.text };
  if (filters.kind) request.kind = filters.kind;
  if (filters.sort) request.sort = filters.sort;
  if (filters.folderId) request.folderId = filters.folderId;
  if (filters.dateFrom) request.dateFrom = filters.dateFrom;
  if (filters.dateTo) request.dateTo = filters.dateTo;
  if (filters.limit) request.limit = filters.limit;
  return request;
}

/** Aliases the scope controls use when they write tokens into the query text. */
const TOKEN_KEY: Record<string, string[]> = {
  kind: ['type', 'kind'],
  sort: ['sort'],
  folderTerm: ['in', 'folder'],
  dateFrom: ['after', 'since'],
  dateTo: ['before', 'until'],
  limit: ['limit'],
};

function stripToken(text: string, keys: readonly string[]): string {
  const pattern = new RegExp(`(^|\\s)(?:${keys.join('|')}):[^\\s]*`, 'gi');
  return text.replace(pattern, ' ').replace(/\s+/g, ' ').trim();
}

export type FilterSlot = keyof typeof TOKEN_KEY;

/** Replaces or removes the token that owns a filter slot, keeping the text canonical. */
export function setFilterToken(text: string, slot: FilterSlot, value: string | null): string {
  const base = stripToken(text, TOKEN_KEY[slot] ?? [slot]);
  if (value === null || value === '') return base;
  return base ? `${base} ${slot}:${value}` : `${slot}:${value}`;
}

/** Current raw token text for a slot, e.g. `photo` for `type:photo`. */
export function readFilterToken(text: string, slot: FilterSlot): string | null {
  const keys = TOKEN_KEY[slot] ?? [slot];
  const match = text.match(new RegExp(`(?:^|\\s)(?:${keys.join('|')}):([^\\s]*)`, 'i'));
  return match ? (match[1] ?? '') : null;
}

export const SORT_LABELS: Record<SortMode, string> = {
  relevance: 'Relevance',
  newest: 'Newest',
  oldest: 'Oldest',
  name: 'Name',
};

export const KIND_LABELS: Record<FileKind, string> = {
  photo: 'Photos',
  video: 'Videos',
  audio: 'Audio',
  document: 'Documents',
};

export const KIND_SINGULAR: Record<FileKind, string> = {
  photo: 'Photo',
  video: 'Video',
  audio: 'Audio',
  document: 'Document',
};