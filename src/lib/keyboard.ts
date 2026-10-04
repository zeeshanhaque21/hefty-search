/**
 * Key handling as a pure function so every shortcut is unit testable and the
 * component stays a thin dispatcher.
 *
 * Choice of bindings, and why:
 * - Arrow keys navigate results. Left/Right are deliberately left alone while
 *   the text field has focus so the caret still works.
 * - Space previews, but only when the result grid owns focus. In the field a
 *   plain Space has to type a space, so Option+Space previews from there.
 * - Tab completes a `type:` kind token, which is the reference app's documented
 *   "type a kind, press Tab" gesture.
 */

export type PanelFocus = 'field' | 'grid' | 'settings' | 'indexing';

export interface KeyContext {
  key: string;
  focus: PanelFocus;
  meta: boolean;
  alt: boolean;
  shift: boolean;
  commandMode: boolean;
  suggestionsOpen: boolean;
  /** True while a `type:`/`kind:` token is being typed at the caret. */
  hasKindToken: boolean;
  hasResults: boolean;
  hasSelection: boolean;
  previewOpen: boolean;
  queryLength: number;
}

export type KeyAction =
  | { type: 'move-next' }
  | { type: 'move-previous' }
  | { type: 'move-row-next' }
  | { type: 'move-row-previous' }
  | { type: 'preview-next' }
  | { type: 'preview-previous' }
  | { type: 'open' }
  | { type: 'preview-toggle' }
  | { type: 'preview-close' }
  | { type: 'accept' }
  | { type: 'suggestion-previous' }
  | { type: 'suggestion-next' }
  | { type: 'complete-kind' }
  | { type: 'focus-field' }
  | { type: 'focus-grid' }
  | { type: 'open-settings' }
  | { type: 'open-indexing' }
  | { type: 'dismiss' }
  | { type: 'clear' };

const ARROWS: Record<string, KeyAction['type'] | undefined> = {
  ArrowDown: 'move-next',
  ArrowUp: 'move-previous',
  ArrowRight: 'move-row-next',
  ArrowLeft: 'move-row-previous',
};

export function resolveKey(context: KeyContext): KeyAction | null {
  const { key, meta, alt } = context;

  if (meta && key === ',') return { type: 'open-settings' };
  if (meta && key === 'Backspace' && context.focus === 'field') return { type: 'clear' };

  const arrow = ARROWS[key];

  if (context.focus === 'settings' || context.focus === 'indexing') {
    if (key === 'Escape') return { type: 'dismiss' };
    return null;
  }

  if (key === 'Escape') {
    if (context.previewOpen) return { type: 'preview-close' };
    if (context.suggestionsOpen) return { type: 'dismiss' };
    return { type: 'dismiss' };
  }

  if (context.focus === 'grid') {
    if (key === ' ') return { type: 'preview-toggle' };
    if (key === 'Enter') return { type: 'open' };
    // Tab is left to the browser so focus can leave the grid. Row jumps in the
    // grid use the modifier bindings, same as the field.
    if (alt && (key === 'ArrowDown' || key === 'ArrowUp' || key === 'ArrowRight' || key === 'ArrowLeft')) {
      return key === 'ArrowDown' || key === 'ArrowRight'
        ? { type: 'move-row-next' }
        : { type: 'move-row-previous' };
    }
    if (key === '/') return { type: 'focus-field' };
    if (arrow) {
      if (context.previewOpen && (key === 'ArrowRight' || key === 'ArrowLeft')) {
        return key === 'ArrowRight' ? { type: 'preview-next' } : { type: 'preview-previous' };
      }
      return { type: arrow };
    }
    return null;
  }

  // Field focus.
  if (alt && key === ' ') return { type: 'preview-toggle' };
  if (alt && (key === 'ArrowDown' || key === 'ArrowUp' || key === 'ArrowRight' || key === 'ArrowLeft')) {
    return key === 'ArrowDown' || key === 'ArrowRight'
      ? { type: 'move-row-next' }
      : { type: 'move-row-previous' };
  }
  if (key === 'Enter') {
    if (context.suggestionsOpen) return { type: 'accept' };
    if (meta) return { type: 'open' };
    return context.hasSelection ? { type: 'open' } : null;
  }
  if (key === 'Tab') return context.hasKindToken ? { type: 'complete-kind' } : null;
  if (key === 'ArrowDown' || key === 'ArrowUp') {
    if (!context.hasResults) return null;
    return { type: key === 'ArrowDown' ? 'move-next' : 'move-previous' };
  }
  return null;
}

/** Shortcut labels for the footer hint row, platform aware. */
export function shortcutLabels(isMac: boolean): Array<{ keys: string; action: string }> {
  const cmd = isMac ? '⌘' : 'Ctrl';
  const alt = isMac ? '⌥' : 'Alt';
  return [
    { keys: '↑↓←→', action: 'Move' },
    { keys: `${alt} ←→`, action: 'Jump row' },
    { keys: 'Enter', action: 'Open' },
    { keys: `${alt} Space`, action: 'Preview' },
    { keys: 'Tab', action: 'Complete kind / move focus' },
    { keys: 'Esc', action: 'Dismiss' },
    { keys: `${cmd} ,`, action: 'Settings' },
    { keys: '/', action: 'Commands' },
  ];
}