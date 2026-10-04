import { useCallback, useEffect, useRef, useState } from 'react';

import type { FileKind, SearchResponse, SearchResult } from '../lib/types';
import type { ResultGroup } from '../lib/results';
import { KIND_LABELS } from '../lib/query';
import { ResultCard, type RowAction } from './ResultCard';
import { AlertIcon, ChevronRightIcon, SearchIcon } from './Icons';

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

/**
 * Heading for a result group, as the reference labels it.
 *
 * The reference crop's group header reads IMAGES where the app's kind filter
 * says "Photos". Only the presentation label changes: the filter chip, the
 * `type:photo` token, the KIND_SINGULAR badges and every error message keep
 * their existing wording, because those are filter and error semantics rather
 * than a heading.
 *
 * KIND_LABELS lives in lib/query.ts and is shared with the filter chips, so the
 * split is made here instead of by editing a shared constant.
 */
const GROUP_HEADINGS: Record<FileKind, string> = {
  photo: 'Images',
  video: 'Videos',
  audio: 'Audio',
  document: 'Documents',
};

function groupHeading(kind: FileKind): string {
  return GROUP_HEADINGS[kind] ?? KIND_LABELS[kind];
}

/**
 * One kind's results as a horizontal strip.
 *
 * The reference lays six square thumbnails side by side and lets the row scroll,
 * so the row is a single tab stop reached through the cards themselves. The
 * chevron is a real control that advances the strip one card, not decoration: it
 * is only rendered while there is more to the right, and it disappears at the
 * end so it can never sit there promising something it cannot do.
 */
function ResultStrip({
  group,
  selectedId,
  renamingId,
  onSelect,
  onAction,
  onBeginRename,
  onRename,
  onRenameCancel,
  onAddToBackpack,
  registerCard,
}: {
  group: ResultGroup;
  selectedId: string | null;
  renamingId: string | null;
  onSelect(id: string): void;
  onAction(action: RowAction, result: SearchResult): void;
  onBeginRename(resultId: string): void;
  onRename(resultId: string, value: string): void;
  onRenameCancel(): void;
  onAddToBackpack(result: SearchResult): void;
  registerCard(id: string, node: HTMLButtonElement | null): void;
}) {
  const rowRef = useRef<HTMLDivElement | null>(null);
  const [more, setMore] = useState(false);

  // Measured rather than assumed: jsdom and a single-result row both report no
  // overflow, and a chevron that cannot scroll anything must not be offered.
  const measure = useCallback(() => {
    const node = rowRef.current;
    if (!node) return;
    setMore(node.scrollWidth - node.clientWidth - node.scrollLeft > 4);
  }, []);

  useEffect(() => {
    measure();
    const node = rowRef.current;
    if (!node) return undefined;
    node.addEventListener('scroll', measure, { passive: true });
    window.addEventListener('resize', measure);
    return () => {
      node.removeEventListener('scroll', measure);
      window.removeEventListener('resize', measure);
    };
  }, [measure, group.items.length]);

  const advance = () => {
    const node = rowRef.current;
    if (!node) return;
    const first = node.firstElementChild as HTMLElement | null;
    const step = first ? first.offsetWidth + 8 : node.clientWidth;
    node.scrollBy({ left: step, behavior: 'smooth' });
  };

  return (
    <div className="strip">
      <div className="group-row" role="listbox" aria-label={groupHeading(group.kind)} ref={rowRef}>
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
      {more ? (
        <button
          type="button"
          className="strip-more"
          aria-label={`Scroll ${groupHeading(group.kind)} results right`}
          onClick={advance}
        >
          <ChevronRightIcon size={16} />
        </button>
      ) : null}
    </div>
  );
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

  return (
    <div className="panel-body">
      {error ? (
        <p className="panel-error" role="alert">
          <AlertIcon size={14} />
          {error}
        </p>
      ) : null}
      {groups.map((group) => (
        <section className="group" key={group.kind} aria-label={groupHeading(group.kind)}>
          <h2 className="group-label">{groupHeading(group.kind)}</h2>
          <ResultStrip
            group={group}
            selectedId={selectedId}
            renamingId={renamingId}
            onSelect={onSelect}
            onAction={onAction}
            onBeginRename={onBeginRename}
            onRename={onRename}
            onRenameCancel={onRenameCancel}
            onAddToBackpack={onAddToBackpack}
            registerCard={registerCard}
          />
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