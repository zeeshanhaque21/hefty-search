import type { SearchResponse, SearchResult } from '../lib/types';
import type { ResultGroup } from '../lib/results';
import { KIND_LABELS } from '../lib/query';
import { formatCount } from '../lib/format';
import { ResultCard, type RowAction } from './ResultCard';
import { AlertIcon, SearchIcon } from './Icons';

interface ResultPanelProps {
  groups: readonly ResultGroup[];
  response: SearchResponse | null;
  error: string | null;
  searching: boolean;
  hasQuery: boolean;
  indexingStopped: boolean;
  selectedId: string | null;
  renamingId: string | null;
  libraryEmpty: boolean;
  foldersCount: number;
  onSelect(id: string): void;
  onAction(action: RowAction, result: SearchResult): void;
  onBeginRename(resultId: string): void;
  onRename(resultId: string, value: string): void;
  onRenameCancel(): void;
  onAddToBackpack(result: SearchResult): void;
  onChooseFolders(): void;
  registerCard(id: string, node: HTMLButtonElement | null): void;
  emptySlot?: React.ReactNode;
}

export function ResultPanel({
  groups,
  response,
  error,
  searching,
  hasQuery,
  indexingStopped,
  selectedId,
  renamingId,
  libraryEmpty,
  foldersCount,
  onSelect,
  onAction,
  onBeginRename,
  onRename,
  onRenameCancel,
  onAddToBackpack,
  onChooseFolders,
  registerCard,
  emptySlot,
}: ResultPanelProps) {
  if (error && groups.length === 0) {
    return (
      <div className="panel-body state-block" role="alert">
        <AlertIcon size={26} />
        <p className="state-title">Search failed</p>
        <p className="state-sub">{error}</p>
      </div>
    );
  }

  if (groups.length === 0 && searching) {
    return (
      <div className="panel-body state-block" aria-live="polite">
        <span className="spinner" />
        <p className="state-sub">Searching your library</p>
      </div>
    );
  }

  if (groups.length === 0) {
    if (libraryEmpty && foldersCount === 0) {
      return (
        <div className="panel-body state-block">
          <SearchIcon size={30} />
          <p className="state-title">No folders indexed yet</p>
          <p className="state-sub">
            Point the app at folders you already own. Nothing is uploaded and no original file is ever
            changed.
          </p>
          <button type="button" className="state-action" onClick={onChooseFolders}>
            Choose folders
          </button>
        </div>
      );
    }

    return (
      <div className="panel-body state-block">
        {emptySlot}
        <SearchIcon size={30} />
        <p className="state-title">No Assets Found</p>
        <p className="state-sub">
          {indexingStopped
            ? 'Indexing stopped.'
            : hasQuery
              ? 'Try a different description, or widen the filters.'
              : 'Type what you remember.'}
        </p>
      </div>
    );
  }

  const total = response?.total ?? 0;

  return (
    <div className="panel-body">
      {error ? (
        <p className="panel-error" role="alert">
          <AlertIcon size={14} />
          {error}
        </p>
      ) : null}
      <p className="panel-count" aria-live="polite">
        {searching ? 'Searching…' : `${formatCount(total)} match${total === 1 ? '' : 'es'}`}
        {response && !response.semanticReady ? ' · lexical only' : ''}
      </p>
      {groups.map((group) => (
        <section className="group" key={group.kind} aria-label={KIND_LABELS[group.kind]}>
          <h2 className="group-label">{KIND_LABELS[group.kind]}</h2>
          <div className="group-row" role="listbox" aria-label={KIND_LABELS[group.kind]}>
            {group.items.map((result) => (
              <ResultCard
                key={result.id}
                result={result}
                selected={result.id === selectedId}
                renaming={result.id === renamingId}
                onSelect={() => onSelect(result.id)}
                onAction={(action) => onAction(action, result)}
                onBeginRename={() => onBeginRename(result.id)}
                onRename={(value) => onRename(result.id, value)}
                onRenameCancel={onRenameCancel}
                onAddToBackpack={() => onAddToBackpack(result)}
                registerRef={(node) => registerCard(result.id, node)}
              />
            ))}
          </div>
        </section>
      ))}
      {response && response.warnings.length > 0 ? (
        <ul className="panel-warnings">
          {response.warnings.map((warning) => (
            <li key={warning}>{warning}</li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}