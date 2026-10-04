import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { App } from '../../src/App';
import { createFixtureBackend } from '../../src/lib/fixtureBackend';
import { setBackendForTesting } from '../../src/lib/backendRuntime';

/**
 * Appearance-contract tests for the panel's resting state.
 *
 * These assert the structure the reference frames actually show: a slim pill
 * with three compact controls, a scope row that is not on screen until asked
 * for, a strip that scrolls, a Backpack that is a button rather than a forced
 * footer, and count and shortcut hints that exist without being permanent
 * chrome. Nothing here asserts a pixel value; the screenshots do that.
 */

async function type(text: string) {
  render(<App />);
  const user = userEvent.setup();
  const field = screen.getByRole('combobox', { name: /search your library/i });
  await user.click(field);
  if (text.length > 0) await user.type(field, text);
  return { user, field };
}

async function showResults(query = 'bridge') {
  const { user, field } = await type(query);
  await waitFor(() => expect(screen.getAllByRole('listbox').length).toBeGreaterThan(0));
  return { user, field };
}

describe('panel resting state matches the reference frames', () => {
  it('keeps the pill to a search icon and three compact controls', async () => {
    const { user } = await type('bridge');
    await waitFor(() => expect(screen.getAllByRole('listbox').length).toBeGreaterThan(0));

    const pill = screen.getByRole('search');
    const controls = within(pill).getAllByRole('button').map((node) => node.getAttribute('aria-label'));
    expect(controls).toEqual(['Clear search', 'Search by image', 'Show filters']);

    // The pill leads with a magnifier, matching the reference crop.
    expect(pill.querySelector('.pill-lead')).not.toBeNull();
    expect(within(pill).getByRole('combobox')).toHaveValue('bridge');

    // The clear control empties the field rather than collapsing the pill.
    await user.click(within(pill).getByRole('button', { name: 'Clear search' }));
    expect(within(pill).getByRole('combobox')).toHaveValue('');
  });

  it('keeps the scope row off screen until the folder control asks for it', async () => {
    const { user, field } = await showResults();

    // Mounted but collapsed: the reference resting state shows no scope chrome,
    // while the controls themselves stay in the accessibility tree.
    const sheet = document.querySelector('.filter-sheet') as HTMLDetailsElement;
    expect(sheet.open).toBe(false);
    expect(screen.queryByLabelText('Date scope')).not.toBeVisible();

    await user.click(screen.getByRole('button', { name: 'Show filters' }));
    expect(screen.getByLabelText('Folder scope')).toBeInTheDocument();
    expect(screen.getByLabelText('Date scope')).toBeInTheDocument();
    expect(screen.getByLabelText('Sort order')).toBeInTheDocument();

    // The toggle now offers to put them away.
    const hide = screen.getByRole('button', { name: 'Hide filters' });
    expect(hide).toHaveAttribute('aria-expanded', 'true');
    expect(sheet.open).toBe(true);

    // An explicit query filter still resolves with the row closed.
    await user.click(hide);
    expect(sheet.open).toBe(false);
    expect(screen.queryByLabelText('Date scope')).not.toBeVisible();
    await user.clear(field);
    await user.type(field, 'bridge type:photo');
    await waitFor(() => expect(screen.getAllByRole('listbox').length).toBeGreaterThan(0));
  });

  it('offers the strip advance control only when the row overflows', async () => {
    await showResults();

    const photos = screen.getByRole('listbox', { name: 'Photos' });
    // jsdom reports zero overflow, so the chevron must not be offered at all.
    expect(photos.scrollWidth - photos.clientWidth).toBe(0);
    expect(screen.queryByRole('button', { name: /scroll photos results right/i })).not.toBeInTheDocument();
  });

  it('keeps the Backpack a round button that does not force its contents open', async () => {
    const { user } = await type('bridge');
    await waitFor(() => expect(screen.getAllByRole('listbox').length).toBeGreaterThan(0));

    expect(screen.queryByRole('region', { name: /backpack/i })).not.toBeInTheDocument();

    const fab = screen.getByRole('button', { name: 'Backpack' });
    expect(fab.className).toBe('fab');
    await user.click(fab);
    expect(screen.getByRole('region', { name: /backpack/i })).toBeInTheDocument();
  });

  it('rests on the pill, the sheet and the Backpack button only', async () => {
    const { user } = await showResults();

    // No permanent action row: the reference resting state carries none, and the
    // controls that used to sit there now live in the collapsed filter row.
    expect(document.querySelector('.tail-tools')).toBeNull();
    for (const name of [/indexing and folders/i, /add folders/i, /^settings$/i]) {
      expect(screen.queryByRole('button', { name })).not.toBeVisible();
    }
    // The Backpack is still a floating round button outside the sheet.
    const fab = screen.getByRole('button', { name: 'Backpack' });
    expect(fab.className).toBe('fab');
    expect(fab.closest('.panel')).toBeNull();

    // Reachable, not deleted: the disclosure exposes all three.
    await user.click(screen.getByRole('button', { name: 'Show filters' }));
    for (const name of [/indexing and folders/i, /add folders/i, /^settings$/i]) {
      expect(screen.getByRole('button', { name })).toBeVisible();
    }
  });

  it('gates the review backdrop on the fixture adapter only', async () => {
    render(<App />);
    // jsdom applies the class, not the resolved colour. The colour itself is
    // proven in real Chromium by the E2E case.
    await waitFor(() => expect(document.body.classList.contains('is-fixture')).toBe(true));

    // A non-fixture backend must not get the wash: the native window stays
    // transparent, and a native IPC failure never falls back to fixtures.
    setBackendForTesting(createFixtureBackend({ id: 'tauri', synthetic: false }));
    const { unmount } = render(<App />);
    unmount();
    await waitFor(() => expect(document.body.classList.contains('is-fixture')).toBe(false));
  });

  it('keeps count and shortcut hints available without permanent chrome', async () => {
    await showResults();

    // Count and readiness are real information, so they are in the document and
    // announced, just not in the reference's resting chrome.
    expect(screen.getByText(/^\d+ matches?/)).toBeInTheDocument();
    expect(screen.getByText(/indexing .+ · models .+/i)).toBeInTheDocument();

    const disclosure = document.querySelector('.detail-disclosure') as HTMLDetailsElement | null;
    expect(disclosure).not.toBeNull();
    expect(disclosure?.open).toBe(false);
    expect(screen.getByText(/⌥Space preview/)).toBeInTheDocument();
  });

  it('reports a scope refusal outside the collapsed filter row', async () => {
    const { user, field } = await showResults();

    await user.clear(field);
    await user.type(field, 'bridge in:NoSuchFolder');
    await waitFor(() => expect(screen.getByText(/no indexed folder matches/i)).toBeInTheDocument());
    // The refusal is a real alert and is reachable with the filter row closed.
    expect(screen.getByRole('alert')).toHaveTextContent(/no indexed folder matches/i);
    expect(screen.queryByLabelText('Folder scope')).not.toBeVisible();
    // The refusal clears the previous result set rather than leaving it beside
    // an error about a different scope.
    await waitFor(() => expect(screen.queryAllByRole('listbox')).toHaveLength(0));
    expect(screen.queryByText(/^\d+ matches?$/)).not.toBeInTheDocument();

    await user.clear(field);
  });
});

