import type { FileKind, FolderSummary, SortMode } from '../lib/types';
import { FILE_KINDS } from '../lib/types';
import { KIND_LABELS, SORT_LABELS, readFilterToken, setFilterToken } from '../lib/query';
import { CloseIcon } from './Icons';

interface ScopeBarProps {
  query: string;
  folders: readonly FolderSummary[];
  /** Why the typed `in:` token could not be resolved, if it could not. */
  folderError: string | null;
  onQuery(next: string): void;
}

const KIND_ORDER: readonly FileKind[] = FILE_KINDS;

const DATE_SCOPES: Array<{ label: string; from: string | null; to: string | null }> = [
  { label: 'Any time', from: null, to: null },
  { label: 'Last 7 days', from: '7d', to: null },
  { label: 'Last 30 days', from: '30d', to: null },
  { label: 'This year', from: `${new Date().getUTCFullYear()}`, to: null },
  { label: 'Before this year', from: null, to: `${new Date().getUTCFullYear() - 1}` },
];

/**
 * Scopes are written back into the query text as `key:value` tokens so the
 * chips, the parser and the backend request can never disagree.
 *
 * The row itself is collapsed by default because the reference panel's resting
 * state carries no scope chrome. It stays a plain region so the select controls
 * keep their own accessible names and the typed-token path is unaffected.
 */
export function ScopeBar({ query, folders, folderError, onQuery }: ScopeBarProps) {
  const kindToken = readFilterToken(query, 'kind');
  const sortToken = readFilterToken(query, 'sort');
  const folderToken = readFilterToken(query, 'folderTerm');
  const afterToken = readFilterToken(query, 'dateFrom');
  const beforeToken = readFilterToken(query, 'dateTo');

  const dateScope = DATE_SCOPES.find(
    (scope) => (scope.from ?? '') === (afterToken ?? '') && (scope.to ?? '') === (beforeToken ?? ''),
  );

  const toggleKind = (kind: FileKind) => {
    onQuery(setFilterToken(query, 'kind', kindToken === kind ? null : kind));
  };

  const setDateScope = (index: number) => {
    const scope = DATE_SCOPES[index];
    if (!scope) return;
    let next = setFilterToken(query, 'dateFrom', scope.from);
    next = setFilterToken(next, 'dateTo', scope.to);
    onQuery(next);
  };

  return (
    <div className="scopes">
      <div className="chips" role="group" aria-label="Kind filter">
        <button
          type="button"
          className={`chip${!kindToken ? ' is-on' : ''}`}
          aria-pressed={!kindToken}
          onClick={() => onQuery(setFilterToken(query, 'kind', null))}
        >
          All
        </button>
        {KIND_ORDER.map((kind) => (
          <button
            key={kind}
            type="button"
            className={`chip${kindToken === kind ? ' is-on' : ''}`}
            aria-pressed={kindToken === kind}
            onClick={() => toggleKind(kind)}
          >
            {KIND_LABELS[kind]}
          </button>
        ))}
      </div>

      <div className="scopes-right">
        <label className="select">
          <span className="select-label">Folder</span>
          <select
            value={folderToken ?? ''}
            aria-label="Folder scope"
            aria-invalid={folderError !== null}
            onChange={(event) => onQuery(setFilterToken(query, 'folderTerm', event.currentTarget.value || null))}
          >
            <option value="">All folders</option>
            {/* The token carries the stable folder id; the path stays readable. */}
            {folders.map((folder) => (
              <option key={folder.id} value={folder.id}>
                {folder.path}
              </option>
            ))}
          </select>
        </label>

        <label className="select">
          <span className="select-label">Date</span>
          <select
            value={dateScope ? String(DATE_SCOPES.indexOf(dateScope)) : '0'}
            aria-label="Date scope"
            onChange={(event) => setDateScope(Number(event.currentTarget.value))}
          >
            {DATE_SCOPES.map((scope, index) => (
              <option key={scope.label} value={index}>
                {scope.label}
              </option>
            ))}
          </select>
        </label>

        <label className="select">
          <span className="select-label">Sort</span>
          <select
            value={sortToken || 'relevance'}
            aria-label="Sort order"
            onChange={(event) => {
              const value = event.currentTarget.value as SortMode;
              onQuery(setFilterToken(query, 'sort', value === 'relevance' ? null : value));
            }}
          >
            {(Object.keys(SORT_LABELS) as SortMode[]).map((mode) => (
              <option key={mode} value={mode}>
                {SORT_LABELS[mode]}
              </option>
            ))}
          </select>
        </label>
      </div>

      {/*
        Scope errors are not rendered here. The row is collapsed at rest, and a
        refusal must never be hidden behind a disclosure, so App owns the alerts
        and keeps them outside this region. `folderError` still flags the select.
      */}
    </div>
  );
}

interface ActiveFilterChipsProps {
  query: string;
  onQuery(next: string): void;
}

/** Small removable chips describing what is actually narrowing the search. */
export function ActiveFilterChips({ query, onQuery }: ActiveFilterChipsProps) {
  const slots: Array<{ slot: 'kind' | 'folderTerm' | 'dateFrom' | 'dateTo' | 'sort' | 'limit'; label: string }> = [
    { slot: 'kind', label: 'type' },
    { slot: 'folderTerm', label: 'in' },
    { slot: 'dateFrom', label: 'after' },
    { slot: 'dateTo', label: 'before' },
    { slot: 'sort', label: 'sort' },
    { slot: 'limit', label: 'limit' },
  ];

  const active = slots
    .map((entry) => ({ ...entry, value: readFilterToken(query, entry.slot) }))
    .filter((entry): entry is { slot: typeof entry.slot; label: string; value: string } => Boolean(entry.value));

  if (active.length === 0) return null;

  return (
    <div className="active-chips" aria-label="Active filters">
      {active.map((entry) => (
        <button
          key={entry.slot}
          type="button"
          className="active-chip"
          onClick={() => onQuery(setFilterToken(query, entry.slot, null))}
          title={`Remove ${entry.label} filter`}
        >
          <span className="active-chip-key">{entry.label}:</span>
          {entry.value}
          <CloseIcon size={13} />
        </button>
      ))}
    </div>
  );
}