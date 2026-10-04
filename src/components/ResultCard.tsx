import { useEffect, useId, useRef, useState } from 'react';

import { formatTimestamp } from '../lib/format';
import type { SearchResult } from '../lib/types';
import { KIND_SINGULAR } from '../lib/query';
import { MoreIcon } from './Icons';
import { Thumb } from './Thumb';

export type RowAction = 'open' | 'reveal' | 'copy-path' | 'remove-index';

interface ResultCardProps {
  result: SearchResult;
  selected: boolean;
  renaming: boolean;
  onSelect(): void;
  onAction(action: RowAction): void;
  onBeginRename(): void;
  onRename(value: string): void;
  onRenameCancel(): void;
  onAddToBackpack(): void;
  registerRef(node: HTMLButtonElement | null): void;
}

export function ResultCard({
  result,
  selected,
  renaming,
  onSelect,
  onAction,
  onBeginRename,
  onRename,
  onRenameCancel,
  onAddToBackpack,
  registerRef,
}: ResultCardProps) {
  // Keyed to the card it was opened for. A new result id or a new selection
  // renders `menuOpen` false without needing a reset effect.
  const [menuState, setMenuState] = useState<{ forId: string; selected: boolean; open: boolean }>({
    forId: result.id,
    selected,
    open: false,
  });
  const menuOpen = menuState.open && menuState.forId === result.id && menuState.selected === selected;
  const renameRef = useRef<HTMLInputElement | null>(null);

  const closeMenu = () => setMenuState((current) => ({ ...current, open: false }));
  const openMenu = () => setMenuState({ forId: result.id, selected, open: true });

  const wrapRef = useRef<HTMLDivElement | null>(null);
  const menuId = useId();

  // F5: a context menu that only closes on its own toggle strands itself.
  // Dismiss on outside pointerdown, on Escape, and whenever the selection or the
  // result itself changes underneath it.
  useEffect(() => {
    if (!menuOpen) return undefined;
    const onPointerDown = (event: PointerEvent | MouseEvent) => {
      const target = event.target as Node | null;
      if (target && wrapRef.current?.contains(target)) return;
      closeMenu();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') closeMenu();
    };
    document.addEventListener('pointerdown', onPointerDown, true);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown, true);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [menuOpen]);

  useEffect(() => {
    if (renaming) renameRef.current?.select();
  }, [renaming]);

  const onDragStart = (event: React.DragEvent<HTMLButtonElement>) => {
    // Internal drag only: an indexed result id, never a raw source path.
    event.dataTransfer.setData('application/x-hefty-result', result.id);
    event.dataTransfer.setData('text/plain', result.name);
    event.dataTransfer.effectAllowed = 'copyMove';
  };

  return (
    <div className={`card-wrap${selected ? ' is-selected' : ''}`} ref={wrapRef}>
      <button
        type="button"
        ref={registerRef}
        className="card"
        role="option"
        aria-selected={selected}
        // Roving tabindex: the selected card is the single tab stop, so Tab can
        // move on to the rest of the panel instead of being trapped here.
        tabIndex={selected ? 0 : -1}
        draggable
        onDragStart={onDragStart}
        onClick={() => {
          closeMenu();
          onSelect();
        }}
        onDoubleClick={() => onAction('open')}
        onContextMenu={(event) => {
          event.preventDefault();
          openMenu();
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
          aria-controls={menuOpen ? menuId : undefined}
          onClick={() => {
            if (menuOpen) closeMenu();
            else openMenu();
          }}
        >
          <MoreIcon size={15} />
        </button>
        {menuOpen ? (
          <div className="menu" role="menu" id={menuId}>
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
            <button type="button" role="menuitem" onClick={() => { closeMenu(); onBeginRename(); }}>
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
