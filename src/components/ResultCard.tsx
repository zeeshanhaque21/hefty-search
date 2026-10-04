import { useEffect, useRef, useState } from 'react';

import { formatTimestamp } from '../lib/format';
import type { SearchResult } from '../lib/types';
import { KIND_SINGULAR } from '../lib/query';
import { MoreIcon } from './Icons';
import { Thumb } from './Thumb';

export type RowAction = 'open' | 'reveal' | 'copy-path' | 'rename' | 'remove-index';

interface ResultCardProps {
  result: SearchResult;
  selected: boolean;
  columns: number;
  renaming: boolean;
  onSelect(): void;
  onAction(action: RowAction): void;
  onRename(value: string): void;
  onRenameCancel(): void;
  onAddToBackpack(): void;
  registerRef(node: HTMLButtonElement | null): void;
}

const MATCH_LABEL: Record<SearchResult['matchType'], string> = {
  semantic: 'visual',
  lexical: 'text',
  ocr: 'OCR',
  filename: 'name',
  mixed: 'mixed',
};

export function ResultCard({
  result,
  selected,
  renaming,
  onSelect,
  onAction,
  onRename,
  onRenameCancel,
  onAddToBackpack,
  registerRef,
}: ResultCardProps) {
  const [menuOpen, setMenuOpen] = useState(false);
  const renameRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    if (renaming) renameRef.current?.select();
  }, [renaming]);

  const closeMenu = () => setMenuOpen(false);

  const onDragStart = (event: React.DragEvent<HTMLButtonElement>) => {
    // Internal drag only: an indexed result id, never a raw source path.
    event.dataTransfer.setData('application/x-hefty-result', result.id);
    event.dataTransfer.setData('text/plain', result.name);
    event.dataTransfer.effectAllowed = 'copyMove';
  };

  return (
    <div className={`card-wrap${selected ? ' is-selected' : ''}`}>
      <button
        type="button"
        ref={registerRef}
        className="card"
        role="option"
        aria-selected={selected}
        tabIndex={-1}
        draggable
        onDragStart={onDragStart}
        onClick={() => {
          closeMenu();
          onSelect();
        }}
        onDoubleClick={() => onAction('open')}
        onContextMenu={(event) => {
          event.preventDefault();
          setMenuOpen(true);
        }}
        title={result.path}
      >
        <span className="card-media">
          <Thumb kind={result.kind} url={result.thumbnailUrl} alt={result.name} />
          {result.timestampSeconds !== undefined ? (
            <span className="card-badge card-badge-time">{formatTimestamp(result.timestampSeconds)}</span>
          ) : null}
          <span className="card-badge card-badge-kind">{KIND_SINGULAR[result.kind]}</span>
        </span>
        {renaming ? (
          <input
            ref={renameRef}
            className="card-rename"
            defaultValue={result.name}
            aria-label={`Rename ${result.name}`}
            onClick={(event) => event.stopPropagation()}
            onKeyDown={(event) => {
              event.stopPropagation();
              if (event.key === 'Enter') onRename(event.currentTarget.value.trim());
              if (event.key === 'Escape') onRenameCancel();
            }}
            onBlur={(event) => {
              const value = event.currentTarget.value.trim();
              if (value && value !== result.name) onRename(value);
              else onRenameCancel();
            }}
          />
        ) : (
          <span className="card-label">{result.name}</span>
        )}
      </button>

      <div className="card-menu-wrap">
        <button
          type="button"
          className="card-menu-button"
          aria-label={`Actions for ${result.name}`}
          aria-haspopup="menu"
          aria-expanded={menuOpen}
          onClick={() => setMenuOpen((open) => !open)}
        >
          <MoreIcon size={15} />
        </button>
        {menuOpen ? (
          <div className="menu" role="menu">
            <button type="button" role="menuitem" onClick={() => { closeMenu(); onAction('open'); }}>
              Open
            </button>
            <button type="button" role="menuitem" onClick={() => { closeMenu(); onAction('reveal'); }}>
              Show in folder
            </button>
            <button type="button" role="menuitem" onClick={() => { closeMenu(); onAction('copy-path'); }}>
              Copy path
            </button>
            <button type="button" role="menuitem" onClick={() => { closeMenu(); onAddToBackpack(); }}>
              Add to Backpack
            </button>
            <button type="button" role="menuitem" onClick={() => { closeMenu(); onAction('rename'); }}>
              Rename
            </button>
            <button
              type="button"
              role="menuitem"
              className="is-danger"
              onClick={() => { closeMenu(); onAction('remove-index'); }}
            >
              Remove from index
            </button>
          </div>
        ) : null}
      </div>
    </div>
  );
}

export { MATCH_LABEL };