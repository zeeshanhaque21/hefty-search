import { forwardRef, type ReactNode } from 'react';

import { ClearIcon, FolderPlusIcon, ScanIcon, SearchIcon } from './Icons';

interface SearchFieldProps {
  /** Panel-level controls rendered on the right of the pill. */
  extraActions?: ReactNode;
  value: string;
  caret: number;
  busy: boolean;
  onChange(value: string, caret: number): void;
  onCaret(caret: number): void;
  onClear(): void;
  onSubmit(): void;
  onImageSearch(): void;
  onAddFolders(): void;
  kindToken: { key: string; value: string } | null;
  kindCompletions: string[];
}

export const SearchField = forwardRef<HTMLInputElement, SearchFieldProps>(function SearchField(
  {
    extraActions,
    value,
    busy,
    onChange,
    onCaret,
    onClear,
    onSubmit,
    onImageSearch,
    onAddFolders,
    kindToken,
    kindCompletions,
  },
  ref,
) {
  const showClear = value.length > 0;

  return (
    <form
      className="pill"
      role="search"
      onSubmit={(event) => {
        event.preventDefault();
        onSubmit();
      }}
    >
      <SearchIcon size={19} className="pill-lead" />

      <div className="pill-field">
        <input
          ref={ref}
          className="pill-input"
          type="text"
          value={value}
          spellCheck={false}
          autoComplete="off"
          autoCorrect="off"
          autoCapitalize="off"
          role="combobox"
          aria-expanded={kindToken !== null}
          aria-autocomplete="list"
          aria-label="Search your library"
          placeholder="Describe what you are looking for"
          onChange={(event) => {
            const next = event.currentTarget;
            onChange(next.value, next.selectionStart ?? next.value.length);
          }}
          onSelect={(event) => onCaret(event.currentTarget.selectionStart ?? 0)}
          onKeyUp={(event) => onCaret(event.currentTarget.selectionStart ?? 0)}
          onClick={(event) => onCaret(event.currentTarget.selectionStart ?? 0)}
        />
        {kindToken ? (
          <span className="pill-hint">
            <span className="pill-hint-key">{kindToken.key}:</span>
            {kindCompletions.length > 0 ? kindCompletions.join(' · ') : 'no match'}
          </span>
        ) : null}
        {busy ? <span className="pill-busy" aria-live="polite" aria-label="Searching" /> : null}
      </div>

      <div className="pill-actions">
        {extraActions}
        {showClear ? (
          <button type="button" className="pill-button" aria-label="Clear search" onClick={onClear}>
            <ClearIcon size={17} />
          </button>
        ) : null}
        <button
          type="button"
          className="pill-button"
          aria-label="Search by image"
          title="Search by image"
          onClick={onImageSearch}
        >
          <ScanIcon size={18} />
        </button>
        <button
          type="button"
          className="pill-button"
          aria-label="Add folders to the index"
          title="Add folders"
          onClick={onAddFolders}
        >
          <FolderPlusIcon size={18} />
        </button>
      </div>
    </form>
  );
});