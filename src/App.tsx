import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { BackpackShelf } from './components/BackpackShelf';
import { IndexingPanel } from './components/IndexingPanel';
import { PreviewPane } from './components/PreviewPane';
import { ResultPanel } from './components/ResultPanel';
import { ScopeBar, ActiveFilterChips } from './components/ScopeBar';
import { SearchField } from './components/SearchField';
import { SettingsPanel } from './components/SettingsPanel';
import { SuggestionList } from './components/SuggestionList';
import { BackpackIcon, CloseIcon, KeyboardIcon } from './components/Icons';
import { parseCommandLine, suggestCommands } from './lib/commands';
import { formatCount } from './lib/format';
import { resolveKey } from './lib/keyboard';
import {
  activeKindToken,
  applyKindCompletion,
  completeKindKind,
  readFilterToken,
  resolveFolderId,
} from './lib/query';
import {
  columnsForWidth,
  flattenGroups,
  groupByKind,
  moveCursor,
  type RowMove,
} from './lib/results';
import type { SearchResult } from './lib/types';
import { usePanel } from './state/usePanel';

// Measured from the reference frames: a 104px square, an 8px gutter, six to a
// row. Both feed the row-jump arithmetic, so the keyboard maths and the drawn
// strip cannot disagree.
const CARD_WIDTH = 104;
const CARD_GAP = 8;

export function App() {
  const panel = usePanel();
  const {
    backend,
    synthetic,
    peopleSearchAvailable,
    appState,
    bootError,
    query,
    setQuery,
    caret,
    setCaret,
    parsed,
    response,
    searchError,
    searching,
    selectedId,
    setSelectedId,
    focus,
    setFocus,
    surface,
    setSurface,
    preview,
    previewError,
    previewLoading,
    panelOpen,
    setPanelOpen,
    backpack,
    addToBackpack,
    removeFromBackpack,
    clearBackpack,
    notice,
    notify,
    dismissNotice,
    renamingId,
    setRenamingId,
    runAction,
    renameFile,
    openPreview,
    closePreview,
    togglePreview,
    addFoldersViaPicker,
    removeFolder,
    pauseIndexing,
    resumeIndexing,
    prepareModels,
    patchSettings,
    toggleBackpackVisible,
    commandHost,
  } = panel;

  const inputRef = useRef<HTMLInputElement | null>(null);
  const rowRef = useRef<HTMLDivElement | null>(null);
  const cardRefs = useRef(new Map<string, HTMLButtonElement>());
  const [rowWidth, setRowWidth] = useState(681);
  const [suggestionIndex, setSuggestionIndex] = useState(0);
  // The reference panel rests at pill plus results sheet. The scope row, the
  // Backpack and the status line are all one click away rather than permanent
  // chrome, so nothing is removed, only not always on screen.
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [backpackOpen, setBackpackOpen] = useState(false);

  const groups = useMemo(() => groupByKind(response?.results ?? []), [response]);
  // The reference strip scrolls rather than wrapping, so keyboard rows follow the
  // strip's own width rather than a fixed card count.
  const rows = useMemo(() => flattenGroups(groups), [groups]);
  const columns = useMemo(
    () => columnsForWidth(rowWidth, CARD_WIDTH, CARD_GAP),
    [rowWidth],
  );

  useEffect(() => {
    const node = rowRef.current;
    if (!node) return undefined;
    const observer = new ResizeObserver((entries) => {
      const entry = entries[0];
      if (entry) setRowWidth(entry.contentRect.width);
    });
    observer.observe(node);
    return () => observer.disconnect();
  }, [groups.length]);

  /*
   * Review wash, fixture adapter only.
   *
   * `body` paints inside the webview, so an opaque body background hides the
   * transparent Tauri window and the desktop with it. The stylesheet therefore
   * defaults to transparent and only paints a stand-in backdrop when the panel
   * is actually answering from synthetic fixtures.
   *
   * `synthetic` comes from the already-resolved backend, so a native IPC
   * failure cannot reach this branch: a native boot error leaves the panel on
   * the transparent background where it belongs.
   */
  useEffect(() => {
    document.body.classList.toggle('is-fixture', synthetic);
    return () => document.body.classList.remove('is-fixture');
  }, [synthetic]);

  const selectedIndex = useMemo(
    () => rows.findIndex((row) => row.result.id === selectedId),
    [rows, selectedId],
  );

  useEffect(() => {
    if (selectedIndex < 0) return;
    const node = cardRefs.current.get(rows[selectedIndex]?.result.id ?? '');
    // Guarded: some embedded webviews and jsdom have no scrollIntoView.
    if (node && typeof node.scrollIntoView === 'function') {
      node.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    }
  }, [selectedIndex, rows]);

  const kindToken = useMemo(() => activeKindToken(query, caret), [query, caret]);
  const kindCompletions = useMemo(
    () => (kindToken ? completeKindKind(kindToken.value) : []),
    [kindToken],
  );
  const commandSuggestions = useMemo(
    () => (parsed.commandMode ? suggestCommands(query) : []),
    [parsed.commandMode, query],
  );
  // F9: Escape closes the list but keeps the half-typed command. Dismissal is
  // keyed to the exact query text it dismissed, so typing re-enables the list
  // without needing an effect to reset anything.
  const [dismissedQuery, setDismissedQuery] = useState<string | null>(null);
  // F1: a typed `in:` token the panel cannot resolve must say so next to the
  // folder control, not silently widen the search.
  const folderTokenValue = readFilterToken(query, 'folderTerm');
  const folderResolution = useMemo(
    () =>
      folderTokenValue === null
        ? null
        : resolveFolderId(folderTokenValue, appState?.folders ?? []),
    [appState?.folders, folderTokenValue],
  );
  const folderError =
    folderResolution && folderResolution.error ? folderResolution.error : null;

  const suggestionsAvailable = commandSuggestions.length > 0 || kindCompletions.length > 0;
  const suggestionsOpen = suggestionsAvailable && dismissedQuery !== query;
  const suggestionCount = suggestionsAvailable ? commandSuggestions.length + kindCompletions.length : 0;
  // Clamped rather than reset by an effect, so a stale index can never point past
  // the end of a shrunken suggestion list.
  const activeSuggestion = suggestionCount === 0 ? 0 : Math.min(suggestionIndex, suggestionCount - 1);

  /** Focuses the field. Selects nothing, so a click never destroys the query. */
  const focusField = useCallback(() => {
    setFocus('field');
    inputRef.current?.focus();
  }, [setFocus]);

  /** Used by the "/" shortcut, where replacing the whole query is the point. */
  const selectField = useCallback(() => {
    setFocus('field');
    inputRef.current?.focus();
    inputRef.current?.select();
  }, [setFocus]);

  /**
   * Focuses the card for a given result id, defaulting to the current
   * selection. Taking the id explicitly keeps focus in step with a selection
   * change that has not rendered yet.
   */
  const focusGrid = useCallback(
    (resultId?: string | null) => {
      setFocus('grid');
      const id = resultId ?? rows[selectedIndex >= 0 ? selectedIndex : 0]?.result.id ?? null;
      if (id) cardRefs.current.get(id)?.focus();
    },
    [rows, selectedIndex, setFocus],
  );

  const moveSelection = useCallback(
    (move: RowMove, focusIt = false): string | null => {
      const total = rows.length;
      const next = moveCursor(selectedIndex, total, move, columns);
      const result = rows[next];
      if (!result) return null;
      setSelectedId(result.result.id);
      if (focusIt) focusGrid(result.result.id);
      return result.result.id;
    },
    [columns, focusGrid, rows, selectedIndex, setSelectedId],
  );

  const stepPreview = useCallback(
    (delta: number) => {
      if (rows.length === 0) return;
      const next = (selectedIndex + delta + rows.length) % rows.length;
      const result = rows[next]?.result;
      if (!result) return;
      setSelectedId(result.id);
      void openPreview(result.id);
    },
    [openPreview, rows, selectedIndex, setSelectedId],
  );

  const runCommandLine = useCallback(
    async (line: string) => {
      const parsedLine = parseCommandLine(line);
      if (!parsedLine) return false;
      if (!parsedLine.spec) {
        notify(`Unknown command /${parsedLine.name}. Try /help.`, 'error');
        return true;
      }
      await parsedLine.spec.run(commandHost, parsedLine.args);
      return true;
    },
    [commandHost, notify],
  );

  const applySuggestion = useCallback(
    (index: number) => {
      const kindIndex = index;
      if (kindIndex < kindCompletions.length) {
        const kind = kindCompletions[kindIndex];
        if (!kind) return;
        const applied = applyKindCompletion(query, caret, kind);
        if (!applied) return;
        setQuery(applied.text);
        setCaret(applied.caret);
        focusField();
        return;
      }
      const suggestion = commandSuggestions[index - kindCompletions.length];
      if (!suggestion) return;
      setQuery(suggestion.insert);
      focusField();
    },
    [caret, commandSuggestions, focusField, kindCompletions, query, setCaret, setQuery],
  );

  const onKeyDown = useCallback(
    (event: React.KeyboardEvent<HTMLDivElement>) => {
      const target = event.target as HTMLElement | null;
      const inField = target === inputRef.current;
      const context = {
        key: event.key,
        focus: (inField ? 'field' : focus) as 'field' | 'grid' | 'settings' | 'indexing',
        meta: event.metaKey || event.ctrlKey,
        alt: event.altKey,
        shift: event.shiftKey,
        commandMode: parsed.commandMode,
        suggestionsOpen,
        hasKindToken: kindToken !== null,
        hasResults: rows.length > 0,
        hasSelection: selectedIndex >= 0,
        // Matches the render condition for the pane: a loading or failed
        // preview is still an open pane that Escape has to close.
        previewOpen: preview !== null || previewLoading || previewError !== null,
        queryLength: query.length,
      };

      // Arrow keys move the caret inside the text field; never steal them there.
      if (inField && (event.key === 'ArrowLeft' || event.key === 'ArrowRight') && !event.altKey) {
        return;
      }

      const action = resolveKey(context);
      if (!action) return;

      switch (action.type) {
        case 'move-next':
        case 'move-previous':
        case 'move-row-next':
        case 'move-row-previous': {
          event.preventDefault();
          // Moving from the field also hands focus to the grid, so Space previews
          // and Tab can then leave it.
          moveSelection(action.type.replace('move-', '') as RowMove, focus !== 'settings' && focus !== 'indexing');
          break;
        }
        case 'open': {
          event.preventDefault();
          if (selectedId) void runAction('open', selectedId);
          break;
        }
        case 'preview-toggle': {
          event.preventDefault();
          togglePreview();
          break;
        }
        case 'preview-close': {
          event.preventDefault();
          closePreview();
          break;
        }
        case 'preview-next':
        case 'preview-previous': {
          event.preventDefault();
          stepPreview(action.type === 'preview-next' ? 1 : -1);
          break;
        }
        case 'accept': {
          event.preventDefault();
          // A complete command runs; anything else accepts the highlighted suggestion.
          if (parsed.commandMode && parseCommandLine(query)?.spec) {
            const line = query;
            setQuery('');
            void runCommandLine(line);
            return;
          }
          if (suggestionsOpen) {
            applySuggestion(activeSuggestion);
            return;
          }
          if (selectedId) void runAction('open', selectedId);
          break;
        }
        case 'complete-kind': {
          event.preventDefault();
          if (kindCompletions.length === 0) return;
          applySuggestion(0);
          break;
        }
        case 'suggestion-next':
        case 'suggestion-previous': {
          event.preventDefault();
          setSuggestionIndex((current) => {
            const delta = action.type === 'suggestion-next' ? 1 : -1;
            return (current + delta + suggestionCount) % Math.max(1, suggestionCount);
          });
          break;
        }
        case 'focus-field': {
          event.preventDefault();
          selectField();
          break;
        }
        case 'focus-grid': {
          event.preventDefault();
          focusGrid();
          break;
        }
        case 'open-settings': {
          event.preventDefault();
          setSurface('settings');
          break;
        }
        case 'open-indexing': {
          event.preventDefault();
          setSurface('indexing');
          break;
        }
        case 'clear': {
          event.preventDefault();
          setQuery('');
          break;
        }
        case 'dismiss': {
          event.preventDefault();
          if (surface !== 'search') {
            setSurface('search');
            return;
          }
          // F9: close the suggestion list first. The half-typed command text is
          // the user's work, so it survives until a second Escape.
          if (suggestionsOpen) {
            setDismissedQuery(query);
            return;
          }
          if (preview) {
            closePreview();
            return;
          }
          if (query.length > 0) {
            setQuery('');
            return;
          }
          setPanelOpen(false);
          break;
        }
      }
    },
    [
      activeSuggestion,
      applySuggestion,
      closePreview,
      focus,
      focusGrid,
      kindCompletions.length,
      kindToken,
      selectField,
      moveSelection,
      parsed.commandMode,
      preview,
      previewError,
      previewLoading,
      query,
      rows.length,
      runAction,
      runCommandLine,
      selectedId,
      selectedIndex,
      setPanelOpen,
      setQuery,
      setSurface,
      suggestionCount,
      suggestionsOpen,
      surface,
      stepPreview,
      togglePreview,
    ],
  );

  const imageSearch = useCallback(async () => {
    try {
      const next = await backend.imageSearch({ screenCapture: true, limit: 60 });
      setSurface('search');
      notify(
        next.total === 0
          ? 'No visual matches for that capture.'
          : `${next.total} visual match${next.total === 1 ? '' : 'es'} for the capture.`,
      );
    } catch (error) {
      notify(error instanceof Error ? error.message : String(error), 'error');
    }
  }, [backend, notify, setSurface]);

  const settings = appState?.settings ?? null;
  const indexing = appState?.indexing ?? null;
  const models = appState?.models ?? null;
  const folders = appState?.folders ?? [];
  const libraryEmpty = folders.length === 0;
  const indexingStopped = indexing?.status === 'paused' || indexing?.status === 'error';

  const onSelect = useCallback(
    (id: string) => {
      setSelectedId(id);
      void openPreview(id);
    },
    [openPreview, setSelectedId],
  );

  if (!panelOpen) {
    return (
      <div className="app is-hidden">
        <button type="button" className="reopen" onClick={() => setPanelOpen(true)}>
          <BackpackIcon size={16} />
          Hefty Search
          <span className="reopen-hint">Click or press /</span>
        </button>
      </div>
    );
  }

  return (
    <div className="app" onKeyDown={onKeyDown}>
      {synthetic ? (
        <p className="banner banner-fixture" role="status">
          Synthetic fixture preview. Not your library and not a real index.
        </p>
      ) : null}

      {bootError ? (
        <p className="banner banner-error" role="alert">
          Desktop backend unavailable: {bootError}
        </p>
      ) : null}

      <div className="stack" data-panel-chrome="" ref={rowRef} onClick={() => focusField()}>
        <SearchField
          ref={inputRef}
            value={query}
            caret={caret}
            busy={searching}
            onChange={(value, nextCaret) => {
              setQuery(value);
              setCaret(nextCaret);
              setSurface('search');
            }}
            onCaret={setCaret}
            onClear={() => {
              setQuery('');
              inputRef.current?.focus();
            }}
            onSubmit={() => {
              if (parsed.commandMode) {
                const line = query;
                setQuery('');
                void runCommandLine(line);
                return;
              }
              focusField();
            }}
            onImageSearch={() => void imageSearch()}
            onToggleFilters={() =>
            setFiltersOpen((open) => {
              // The filter row and the settings/indexing sheets are both
              // popovers anchored under the pill, so they overlap. Opening one
              // closes the other rather than stacking them.
              if (!open && surface !== 'search') setSurface('search');
              return !open;
            })
          }
            filtersOpen={filtersOpen}
            kindToken={kindToken}
            kindCompletions={kindCompletions}
          />

          {/*
          Scope refusals live outside the disclosure on purpose: a collapsed row
          must never be the reason an error is hard to find.
        */}
        {folderError || parsed.errors.length > 0 ? (
          <div className="glass scope-alerts">
            {folderError ? (
              <p className="scopes-error" role="alert">
                {folderError}
              </p>
            ) : null}
            {parsed.errors.length > 0 ? (
              <p className="scopes-error" role="status">
                {parsed.errors.join(' ')}
              </p>
            ) : null}
          </div>
        ) : null}

        {/*
          The scope row collapses with the pill's folder control. It stays a
          native disclosure rather than being unmounted, so the labelled select
          controls remain in the accessibility tree and a screen reader or a
          keyboard user still reaches them.
        */}
        <details className="glass panel filter-sheet" open={filtersOpen} id="panel-filters">
          <summary className="visually-hidden">Filters</summary>
          <ScopeBar query={query} folders={folders} folderError={folderError} onQuery={setQuery} />
          <ActiveFilterChips query={query} onQuery={setQuery} />
          {/*
            Indexing, folders and settings live here so the resting panel carries
            only the pill, the sheet and the Backpack. Nothing is removed: the
            same handlers back the ⌘, shortcut, the slash commands and the row
            menu, so the surfaces stay reachable without opening anything.
          */}
          <div className="filter-tools">
            {/*
              Opening a surface closes this row, because the sheet is a popover
              anchored in the same place and would otherwise sit on top of the
              very buttons that opened it.

              Focus has to move with it. Collapsing a row that contains the
              focused control unmounts it, and focus falls back to <body>,
              which is outside this element's key handler: Escape, the arrows
              and every shortcut then do nothing until the user clicks back into
              the panel. Handing focus to the field keeps the panel keyboard
              alive and is where it already lives.
            */}
            <button
              type="button"
              className="button"
              aria-pressed={surface === 'indexing'}
              onClick={(event) => {
                event.stopPropagation();
                setFiltersOpen(false);
                setSurface(surface === 'indexing' ? 'search' : 'indexing');
                focusField();
              }}
            >
              Indexing and folders
            </button>
            <button
              type="button"
              className="button"
              onClick={(event) => {
                event.stopPropagation();
                void addFoldersViaPicker();
              }}
            >
              Add folders
            </button>
            <button
              type="button"
              className="button"
              aria-pressed={surface === 'settings'}
              onClick={(event) => {
                event.stopPropagation();
                setFiltersOpen(false);
                setSurface(surface === 'settings' ? 'search' : 'settings');
                focusField();
              }}
            >
              Settings
            </button>
          </div>
          {/*
            Count, semantic readiness, index and model status and the shortcut
            hints live here rather than in a bar of their own. A second
            collapsed strip below the Backpack button was still permanent
            chrome: the reference resting state has no such bar.
          */}
          <div className="filter-detail">
            {/*
              Count, semantic readiness, index and model status and the shortcut
              hints live here rather than in a bar of their own. A second
              collapsed strip below the Backpack button was still permanent
              chrome: the reference resting state has no such bar.

              Nested one level further because at the configured native height
              the row has to leave room for the results sheet. The controls
              above it are never inside this.
            */}
            <details className="filter-meta">
              <summary>Count, status and shortcuts</summary>
              <div className="filter-detail-body">
                {/*
                  A count with nothing behind it is a lie: it only renders when a
                  result set exists, so a refused scope shows the refusal alone.
                */}
                {groups.length > 0 ? (
                  <p className="panel-count" aria-live="polite">
                    {searching
                      ? 'Searching…'
                      : `${formatCount(response?.total ?? 0)} match${(response?.total ?? 0) === 1 ? '' : 'es'}`}
                    {response && !response.semanticReady ? ' · lexical only' : ''}
                  </p>
                ) : null}
                <p className="detail-status">
                  Indexing {indexing?.status ?? 'unknown'} · models {models?.ready ? 'ready' : 'not ready'}
                </p>
                <span className="foot-right">
                  <KeyboardIcon size={14} />
                  <span>↑↓ move · ⌥←→ row · Enter open · ⌥Space preview · / commands</span>
                </span>
              </div>
            </details>
          </div>
        </details>

        {suggestionsOpen ? (
          <div className="glass panel">
            <SuggestionList
              commandSuggestions={commandSuggestions}
              kindCompletions={kindCompletions}
              activeIndex={activeSuggestion}
              onPick={applySuggestion}
            />
          </div>
        ) : null}

        <div className={`glass panel${preview ? ' has-preview' : ''}`}>
          <div className="panel-main">
            <ResultPanel
              groups={groups}
              response={response}
              error={searchError}
              searching={searching}
              hasQuery={parsed.text.trim().length > 0}
              indexingStopped={indexingStopped}
              selectedId={selectedId}
              renamingId={renamingId}
              libraryEmpty={libraryEmpty}
              foldersCount={folders.length}
              onSelect={onSelect}
              onAction={(action, result: SearchResult) => void runAction(action, result.id)}
              onBeginRename={setRenamingId}
              onRename={(id, value) => void renameFile(id, value)}
              onRenameCancel={() => setRenamingId(null)}
              onAddToBackpack={(result) => {
                // Adding something is an implicit request to see the shelf, and
                // once asked for it stays up so Empty still has somewhere to land.
                setBackpackOpen(true);
                addToBackpack(result);
              }}
              onChooseFolders={() => void addFoldersViaPicker()}
              registerCard={(id, node) => {
                if (node) cardRefs.current.set(id, node);
                else cardRefs.current.delete(id);
              }}
            />
          </div>

          {preview || previewLoading || previewError ? (
            <PreviewPane
              preview={preview}
              loading={previewLoading}
              error={previewError}
              onClose={closePreview}
              onNext={() => stepPreview(1)}
              onPrevious={() => stepPreview(-1)}
              position={selectedIndex >= 0 ? `${selectedIndex + 1} / ${rows.length}` : undefined}
            />
          ) : null}
        </div>

        {/*
          The Backpack is a round button below the sheet, matching the
          reference, and its contents only appear when it holds something or the
          button was pressed. It is not a permanent footer.
        */}
        <div className="panel-tail">
          {/*
            {/*
            The reference resting state is the pill, the sheet and this one
            floating button. Indexing, folders and settings live inside the
            collapsed filter row instead of a permanent action row, and stay
            reachable by their keyboard shortcuts and slash commands either way.
          */}
          <button
            type="button"
            className="fab"
            aria-label="Backpack"
            aria-expanded={backpackOpen}
            aria-pressed={settings?.backpackEnabled ?? false}
            onClick={() => {
              toggleBackpackVisible();
              setBackpackOpen((open) => !open);
            }}
          >
            <BackpackIcon size={18} />
          </button>
          {/*
            `backpackOpen` is this session's visibility; `backpackEnabled` is the
            persisted preference the toggle still writes through. Either one
            having something to show brings the shelf up.
          */}
          {backpackOpen || backpack.length > 0 ? (
            <div className="glass panel panel-foot-panel">
              <BackpackShelf
                entries={backpack}
                visible
                onClose={() => setBackpackOpen(false)}
                onOpen={(id) => void runAction('open', id)}
                onReveal={(id) => void runAction('reveal', id)}
                onRemove={(id) => {
                  removeFromBackpack(id);
                  notify('Removed from backpack.');
                }}
                onClear={() => {
                  clearBackpack();
                  notify('Backpack emptied.');
                }}
                notify={notify}
              />
            </div>
          ) : null}
        </div>

        {surface === 'settings' && settings ? (
          <SettingsPanel
            settings={settings}
            models={models ?? { ready: false, downloading: false, progress: 0, message: '' }}
            peopleSearchAvailable={peopleSearchAvailable}
            onChange={(patch) => void patchSettings(patch)}
            onClose={() => setSurface('search')}
            onPrepareModels={() => void prepareModels()}
          />
        ) : null}

        {surface === 'indexing' && indexing ? (
          <IndexingPanel
            indexing={indexing}
            models={models ?? { ready: false, downloading: false, progress: 0, message: '' }}
            folders={folders}
            errors={appState?.errors ?? []}
            onChooseFolders={() => void addFoldersViaPicker()}
            onRemoveFolder={(id) => void removeFolder(id)}
            onPause={() => void pauseIndexing()}
            onResume={() => void resumeIndexing()}
            onPrepareModels={() => void prepareModels()}
            onClose={() => setSurface('search')}
          />
        ) : null}

        {notice ? (
          <p className={`notice notice-${notice.tone}`} role="status">
            {notice.tone === 'error' ? <CloseIcon size={14} /> : null}
            <span className="notice-text">{notice.message}</span>
            <button type="button" className="icon-button" aria-label="Dismiss message" onClick={dismissNotice}>
              <CloseIcon size={14} />
            </button>
          </p>
        ) : null}
      </div>

      <span className="visually-hidden" aria-live="polite">
        {rows.length} results in {groups.length} kinds
        {models ? (models.ready ? '. Models ready.' : '. Models not ready.') : ''}
      </span>
    </div>
  );
}