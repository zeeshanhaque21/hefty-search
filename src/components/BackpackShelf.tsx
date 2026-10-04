import { useState } from 'react';

import type { BackpackEntry } from '../state/usePanel';
import type { FileKind } from '../lib/types';
import { BackpackIcon, CloseIcon, AlertIcon } from './Icons';
import { Thumb } from './Thumb';

interface BackpackShelfProps {
  entries: readonly BackpackEntry[];
  visible: boolean;
  onClose(): void;
  onOpen(id: string): void;
  onReveal(id: string): void;
  onRemove(id: string): void;
  onClear(): void;
  notify(message: string, tone?: 'info' | 'error'): void;
}

const RESULT_MIME = 'application/x-hefty-result';

/**
 * A shelf of indexed files waiting to be dealt with.
 *
 * Dragging a result card in is a real operation on an indexed record. Dropping a
 * file from the desktop is refused out loud rather than pretending to import
 * something the backend cannot accept.
 */
export function BackpackShelf({
  entries,
  visible,
  onClose,
  onOpen,
  onReveal,
  onRemove,
  onClear,
  notify,
}: BackpackShelfProps) {
  const [dragActive, setDragActive] = useState(false);

  if (!visible) return null;

  const onDrop = (event: React.DragEvent<HTMLDivElement>) => {
    event.preventDefault();
    setDragActive(false);
    const resultId = event.dataTransfer.getData(RESULT_MIME);
    if (resultId) {
      notify('That result is already indexed. Use Add to Backpack from its row menu.');
      return;
    }
    const files = event.dataTransfer.files;
    if (files.length > 0) {
      notify(
        'Dropping files from the desktop is not wired in this build. Add folders to the index instead.',
        'error',
      );
      return;
    }
    notify('Nothing usable was dropped.', 'error');
  };

  const kinds = new Set<FileKind>(entries.map((entry) => entry.kind));

  return (
    <section
      className={`backpack${dragActive ? ' is-dragging' : ''}`}
      aria-label="Backpack"
      onDragOver={(event) => {
        event.preventDefault();
        setDragActive(true);
      }}
      onDragLeave={() => setDragActive(false)}
      onDrop={onDrop}
    >
      <header className="backpack-head">
        <span className="backpack-title">
          <BackpackIcon size={16} />
          Backpack
          <span className="backpack-count">{entries.length}</span>
        </span>
        <span className="backpack-kinds">{[...kinds].join(' · ') || 'empty'}</span>
        <span className="backpack-tools">
          <button type="button" className="link-button" onClick={onClear} disabled={entries.length === 0}>
            Empty
          </button>
          <button type="button" className="icon-button" aria-label="Hide backpack" onClick={onClose}>
            <CloseIcon size={15} />
          </button>
        </span>
      </header>

      {entries.length === 0 ? (
        <p className="backpack-empty">
          <AlertIcon size={14} />
          Empty. Add results from a row menu, then drag them out.
        </p>
      ) : (
        <ul className="backpack-items">
          {entries.map((entry) => (
            <li key={entry.id} className="backpack-item">
              <Thumb kind={entry.kind} url={entry.thumbnailUrl} alt={entry.name} rounded={7} />
              <span className="backpack-name" title={entry.path}>
                {entry.name}
              </span>
              <span className="backpack-actions">
                <button type="button" className="link-button" onClick={() => onOpen(entry.id)}>
                  Open
                </button>
                <button type="button" className="link-button" onClick={() => onReveal(entry.id)}>
                  Show
                </button>
                <button
                  type="button"
                  className="icon-button"
                  aria-label={`Remove ${entry.name} from backpack`}
                  onClick={() => onRemove(entry.id)}
                >
                  <CloseIcon size={14} />
                </button>
              </span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}