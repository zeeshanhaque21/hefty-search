import { describe, expect, it } from 'vitest';

import { resolveKey, shortcutLabels, type KeyContext } from '../../src/lib/keyboard';

function context(overrides: Partial<KeyContext> = {}): KeyContext {
  return {
    key: '',
    focus: 'field',
    meta: false,
    alt: false,
    shift: false,
    commandMode: false,
    suggestionsOpen: false,
    hasKindToken: false,
    hasResults: true,
    hasSelection: true,
    previewOpen: false,
    queryLength: 6,
    ...overrides,
  };
}

describe('resolveKey in the search field', () => {
  it('moves through results with the vertical arrows', () => {
    expect(resolveKey(context({ key: 'ArrowDown' }))).toEqual({ type: 'move-next' });
    expect(resolveKey(context({ key: 'ArrowUp' }))).toEqual({ type: 'move-previous' });
  });

  it('does nothing on the arrows when there is nothing to move through', () => {
    expect(resolveKey(context({ key: 'ArrowDown', hasResults: false }))).toBeNull();
  });

  it('jumps a row with Option plus a horizontal arrow', () => {
    expect(resolveKey(context({ key: 'ArrowRight', alt: true }))).toEqual({ type: 'move-row-next' });
    expect(resolveKey(context({ key: 'ArrowLeft', alt: true }))).toEqual({ type: 'move-row-previous' });
  });

  it('leaves the horizontal arrows to the caret', () => {
    expect(resolveKey(context({ key: 'ArrowLeft' }))).toBeNull();
    expect(resolveKey(context({ key: 'ArrowRight' }))).toBeNull();
  });

  it('previews on Option+Space, because plain Space has to type', () => {
    expect(resolveKey(context({ key: ' ', alt: true }))).toEqual({ type: 'preview-toggle' });
    expect(resolveKey(context({ key: ' ' }))).toBeNull();
  });

  it('completes a kind token on Tab only while one is being typed', () => {
    expect(resolveKey(context({ key: 'Tab', hasKindToken: true }))).toEqual({ type: 'complete-kind' });
    expect(resolveKey(context({ key: 'Tab' }))).toBeNull();
  });

  it('opens the selection with Enter and clears with Command+Backspace', () => {
    expect(resolveKey(context({ key: 'Enter' }))).toEqual({ type: 'open' });
    expect(resolveKey(context({ key: 'Enter', hasSelection: false }))).toBeNull();
    expect(resolveKey(context({ key: 'Backspace', meta: true }))).toEqual({ type: 'clear' });
  });

  it('accepts a suggestion instead of opening a file', () => {
    expect(resolveKey(context({ key: 'Enter', suggestionsOpen: true }))).toEqual({ type: 'accept' });
  });

  it('dismisses on Escape', () => {
    expect(resolveKey(context({ key: 'Escape' }))).toEqual({ type: 'dismiss' });
  });
});

describe('resolveKey in the result grid', () => {
  const grid = { focus: 'grid' } as const;

  it('previews on plain Space', () => {
    expect(resolveKey(context({ ...grid, key: ' ' }))).toEqual({ type: 'preview-toggle' });
  });

  it('leaves Tab to the browser so focus can leave the grid', () => {
    expect(resolveKey(context({ ...grid, key: 'Tab' }))).toBeNull();
    expect(resolveKey(context({ ...grid, key: 'Tab', shift: true }))).toBeNull();
  });

  it('jumps a row with the modifier arrows instead', () => {
    expect(resolveKey(context({ ...grid, key: 'ArrowRight', alt: true }))).toEqual({ type: 'move-row-next' });
    expect(resolveKey(context({ ...grid, key: 'ArrowLeft', alt: true }))).toEqual({ type: 'move-row-previous' });
    expect(resolveKey(context({ ...grid, key: 'ArrowDown', alt: true }))).toEqual({ type: 'move-row-next' });
  });

  it('steps through the preview with the horizontal arrows', () => {
    expect(resolveKey(context({ ...grid, key: 'ArrowRight', previewOpen: true }))).toEqual({
      type: 'preview-next',
    });
    expect(resolveKey(context({ ...grid, key: 'ArrowLeft', previewOpen: true }))).toEqual({
      type: 'preview-previous',
    });
  });

  it('navigates by row instead when the preview is closed', () => {
    expect(resolveKey(context({ ...grid, key: 'ArrowRight' }))).toEqual({ type: 'move-row-next' });
  });

  it('returns to the field on slash', () => {
    expect(resolveKey(context({ ...grid, key: '/' }))).toEqual({ type: 'focus-field' });
  });
});

describe('resolveKey globally', () => {
  it('opens settings with Command+comma', () => {
    expect(resolveKey(context({ key: ',', meta: true }))).toEqual({ type: 'open-settings' });
  });

  it('closes the preview before dismissing anything else', () => {
    expect(resolveKey(context({ key: 'Escape', previewOpen: true }))).toEqual({ type: 'preview-close' });
  });

  it('only Escape acts inside a sheet', () => {
    expect(resolveKey(context({ focus: 'settings', key: 'ArrowDown' }))).toBeNull();
    expect(resolveKey(context({ focus: 'indexing', key: 'Escape' }))).toEqual({ type: 'dismiss' });
  });
});

describe('shortcutLabels', () => {
  it('uses platform glyphs on mac and words elsewhere', () => {
    expect(shortcutLabels(true).some((entry) => entry.keys === '⌘ ,')).toBe(true);
    expect(shortcutLabels(true).some((entry) => entry.action.includes('row'))).toBe(true);
    expect(shortcutLabels(false).some((entry) => entry.keys === 'Ctrl ,')).toBe(true);
  });
});