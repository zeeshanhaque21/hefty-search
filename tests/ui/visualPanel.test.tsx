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

    const photos = screen.getByRole('listbox', { name: 'Images' });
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

  it('shows no resting chrome below the results sheet', async () => {
    await showResults();

    // A collapsed full-width bar under the Backpack button is still chrome the
    // reference does not have. There must be no such bar at rest.
    expect(document.querySelector('.detail-disclosure')).toBeNull();
    expect(screen.queryByText(/⌥Space preview/)).not.toBeVisible();
    expect(screen.queryByText(/indexing .+ · models .+/i)).not.toBeVisible();

    // The Backpack row is the last thing the panel renders: nothing is drawn below
    // it at rest, which is what the "no extra bar" requirement actually means.
    const stack = document.querySelector('[data-panel-chrome]') as HTMLElement;
    const children = Array.from(stack.children);
    expect(children[children.length - 1]?.className).toBe('panel-tail');
    expect(stack.querySelectorAll(':scope > .glass')).toHaveLength(2);
  });

  it('keeps count and readiness reachable through the filter row', async () => {
    const { user } = await showResults();

    // Real information, so it is in the document and announced even while
    // hidden, and it lives inside the one collapsed row rather than a bar of
    // its own.
    expect(screen.getByText(/^\d+ matches?/)).toBeInTheDocument();
    expect(screen.getByText(/indexing .+ · models .+/i)).toBeInTheDocument();
    expect(screen.getByText(/⌥Space preview/)).toBeInTheDocument();

    const sheet = document.querySelector('.filter-sheet') as HTMLDetailsElement;
    expect(sheet.contains(screen.getByText(/⌥Space preview/))).toBe(true);
    expect(sheet.open).toBe(false);

    // One level further down, because at the configured native window height the
    // filter row has to leave room for the results. A native disclosure, not a
    // field hidden from the accessibility tree.
    const meta = document.querySelector('.filter-meta') as HTMLDetailsElement;
    expect(meta).not.toBeNull();
    expect(meta.open).toBe(false);

    await user.click(screen.getByRole('button', { name: 'Show filters' }));
    await user.click(screen.getByText(/count, status and shortcuts/i));
    expect(screen.getByText(/^\d+ matches?/)).toBeVisible();
    expect(screen.getByText(/indexing .+ · models .+/i)).toBeVisible();
    expect(screen.getByText(/⌥Space preview/)).toBeVisible();
  });

  it('names the photo result group IMAGES like the reference, filters aside', async () => {
    const { user } = await showResults();

    // The reference crop's group header reads IMAGES. Only the result group
    // heading changes; the kind filter chip and the `type:photo` token keep
    // saying Photos, because those are filter semantics.
    const heading = screen.getByRole('heading', { name: /images/i });
    expect(heading.textContent).toBe('Images');
    expect(screen.getByRole('listbox', { name: 'Images' })).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Show filters' }));
    const chips = screen.getByRole('group', { name: /kind filter/i });
    expect(chips).toHaveTextContent('Photos');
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

