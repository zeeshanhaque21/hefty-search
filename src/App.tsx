import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { BackpackShelf } from './components/BackpackShelf';
import { IndexingPanel } from './components/IndexingPanel';
import { PreviewPane } from './components/PreviewPane';
import { ResultPanel } from './components/ResultPanel';
import { ScopeBar, ActiveFilterChips } from './components/ScopeBar';
import { SearchField } from './components/SearchField';
import { SettingsPanel } from './components/SettingsPanel';
import { SuggestionList } from './components/SuggestionList';
import { BackpackIcon, CloseIcon, GearIcon, KeyboardIcon } from './components/Icons';
import { parseCommandLine, suggestCommands } from './lib/commands';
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

const CARD_WIDTH = 152;
const CARD_GAP = 16;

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
  const [rowWidth, setRowWidth] = useState(880);
  const [suggestionIndex, setSuggestionIndex] = useState(0);

  const groups = useMemo(() => groupByKind(response?.results ?? []), [response]);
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

      <div className="stack" onClick={() => focusField()}>
        <div className="pill-row">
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
            onAddFolders={() => void addFoldersViaPicker()}
            kindToken={kindToken}
            kindCompletions={kindCompletions}
            extraActions={
              <div className="side-actions">
                <button
                  type="button"
                  className="pill-button"
                  aria-label="Indexing and folders"
                  aria-pressed={surface === 'indexing'}
                  title="Indexing and folders"
                  onClick={() => setSurface(surface === 'indexing' ? 'search' : 'indexing')}
                >
                  <span className="side-dot" data-active={indexing?.status === 'running' ? 'yes' : 'no'} />
                </button>
                <button
                  type="button"
                  className="pill-button"
                  aria-label="Settings"
                  aria-pressed={surface === 'settings'}
                  title="Settings"
                  onClick={() => setSurface(surface === 'settings' ? 'search' : 'settings')}
                >
                  <GearIcon size={18} />
                </button>
              </div>
            }
          />

          <button
            type="button"
            className="fab"
            aria-label="Backpack"
            aria-pressed={settings?.backpackEnabled ?? false}
            onClick={toggleBackpackVisible}
          >
            <BackpackIcon size={21} />
          </button>
        </div>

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
            <ScopeBar
              query={query}
              folders={folders}
              parsedErrors={parsed.errors}
              folderError={folderError}
              onQuery={setQuery}
            />
            <ActiveFilterChips query={query} onQuery={setQuery} />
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
              onAddToBackpack={addToBackpack}
              onChooseFolders={() => void addFoldersViaPicker()}
              registerCard={(id, node) => {
                if (node) cardRefs.current.set(id, node);
                else cardRefs.current.delete(id);
              }}
            />
            <footer className="panel-foot">
              <span className="foot-left">
                {settings?.backpackEnabled ? (
                  <BackpackShelf
                    entries={backpack}
                    visible
                    onClose={toggleBackpackVisible}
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
                ) : null}
              </span>
              <span className="foot-right">
                <KeyboardIcon size={14} />
                <span>↑↓ move · ⌥←→ row · Enter open · ⌥Space preview · / commands</span>
              </span>
            </footer>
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