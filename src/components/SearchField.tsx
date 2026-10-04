import { forwardRef } from 'react';

import { ClearIcon, FolderPlusIcon, ScanIcon, SearchIcon } from './Icons';

interface SearchFieldProps {
  value: string;
  caret: number;
  busy: boolean;
  onChange(value: string, caret: number): void;
  onCaret(caret: number): void;
  onClear(): void;
  onSubmit(): void;
  onImageSearch(): void;
  /** The folder control opens the collapsed filter row rather than adding a folder. */
  onToggleFilters(): void;
  filtersOpen: boolean;
  kindToken: { key: string; value: string } | null;
  kindCompletions: string[];
}

/**
 * The pill itself. The reference keeps it to a search icon, the query and three
 * compact controls on the right, so every other control lives in the filter row
 * the third one opens.
 */
export const SearchField = forwardRef<HTMLInputElement, SearchFieldProps>(function SearchField(
  {
    value,
    busy,
    onChange,
    onCaret,
    onClear,
    onSubmit,
    onImageSearch,
    onToggleFilters,
    filtersOpen,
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
      <SearchIcon size={18} className="pill-lead" />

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
          <ScanIcon size={17} />
        </button>
        <button
          type="button"
          className="pill-button"
          aria-label={filtersOpen ? 'Hide filters' : 'Show filters'}
          aria-expanded={filtersOpen}
          aria-controls="panel-filters"
          title="Filters"
          onClick={(event) => {
            event.stopPropagation();
            onToggleFilters();
          }}
        >
          <FolderPlusIcon size={17} />
        </button>
      </div>
    </form>
  );
});