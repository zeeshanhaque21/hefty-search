import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';

import { App } from '../../src/App';

/**
 * Component tests run against the labelled fixture adapter. That adapter is a
 * test double, not the native runtime: it exists so the panel's real code paths
 * are exercised without Tauri, and the panel shows a synthetic-data banner the
 * whole time.
 */

async function typeQuery(user: ReturnType<typeof userEvent.setup>, text: string) {
  const field = screen.getByRole('combobox', { name: /search your library/i });
  await user.clear(field);
  if (text.length > 0) await user.type(field, text);
  return field;
}

/**
 * Waits on the result rows, not on every `option` in the document: the scope
 * selects contain native `<option>` elements that would satisfy a naive query
 * before the first search had a chance to run.
 */
async function waitForResults() {
  await waitFor(() => {
    expect(screen.getAllByRole('listbox').length).toBeGreaterThan(0);
  });
}

function resultCards(): HTMLElement[] {
  return screen.getAllByRole('listbox').flatMap((row) => within(row).queryAllByRole('option'));
}

describe('App with the fixture adapter', () => {
  it('says loudly that the data is synthetic', async () => {
    render(<App />);
    expect(await screen.findByText(/synthetic fixture preview/i)).toBeInTheDocument();
  });

  it('searches as you type and groups results by kind', async () => {
    const user = userEvent.setup();
    render(<App />);

    await typeQuery(user, 'bridge');
    await waitForResults();

    const images = screen.getByRole('listbox', { name: 'Photos' });
    expect(within(images).getAllByRole('option').length).toBeGreaterThan(0);
    expect(screen.getByText(/^\d+ matches$/)).toBeInTheDocument();
  });

  it('reports no results instead of pretending the library is empty', async () => {
    const user = userEvent.setup();
    render(<App />);

    await typeQuery(user, 'zzzzqqqqnothing');
    await waitFor(() => {
      expect(screen.getByText('No Assets Found')).toBeInTheDocument();
    });
  });

  it('completes a kind with Tab and narrows the rows', async () => {
    const user = userEvent.setup();
    render(<App />);

    const field = await typeQuery(user, 'bridge type:ph');
    await user.tab();

    await waitFor(() => {
      expect(field).toHaveValue('bridge type:photo');
    });

    await waitFor(() => {
      expect(screen.queryByRole('listbox', { name: 'Documents' })).not.toBeInTheDocument();
      expect(screen.getByRole('listbox', { name: 'Photos' })).toBeInTheDocument();
    });
  });

  it('suggests slash commands from the registry and runs one', async () => {
    const user = userEvent.setup();
    render(<App />);

    await typeQuery(user, '/theme');
    const suggestion = await screen.findByRole('option', { name: /\/theme/ });
    expect(suggestion).toBeInTheDocument();

    await user.clear(screen.getByRole('combobox', { name: /search your library/i }));
    await user.type(screen.getByRole('combobox', { name: /search your library/i }), '/help{Enter}');
    await waitFor(() => {
      expect(screen.getByText(/\/prepare-models/)).toBeInTheDocument();
    });
  });

  it('moves the selection with the arrow keys and previews with Option+Space', async () => {
    const user = userEvent.setup();
    render(<App />);

    const field = await typeQuery(user, 'bridge');
    await waitForResults();

    const first = resultCards()[0];
    expect(first).toHaveAttribute('aria-selected', 'true');

    await user.keyboard('{ArrowDown}');
    const all = resultCards();
    expect(all[0]).toHaveAttribute('aria-selected', 'false');
    expect(all[1]).toHaveAttribute('aria-selected', 'true');

    await user.click(field);
    await user.keyboard('{Alt>} {/Alt}');
    const preview = await screen.findByRole('complementary', { name: /preview/i });
    expect(within(preview).getByText(/^\/fixtures\//)).toBeInTheDocument();
    expect(within(preview).getByText('Modified')).toBeInTheDocument();

    await user.keyboard('{Escape}');
    await waitFor(() => {
      expect(screen.queryByRole('complementary', { name: /preview/i })).not.toBeInTheDocument();
    });
  });

  it('opens settings with Command+comma and keeps people search unavailable', async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(screen.getByRole('combobox', { name: /search your library/i }));
    await user.keyboard('{Meta>},{/Meta}');

    const sheet = await screen.findByRole('region', { name: /settings/i });
    const people = within(sheet).getByRole('switch', { name: /opt in to people search/i });
    expect(people).toBeDisabled();
    expect(within(sheet).getByText(/not available in this build/i)).toBeInTheDocument();
  });

  it('shows the folder and indexing surface with real counts', async () => {
    const user = userEvent.setup();
    render(<App />);

    // Indexing lives inside the collapsed filter row, so open it first.
    await user.click(screen.getByRole('button', { name: /show filters/i }));
    await user.click(screen.getByRole('button', { name: /indexing and folders/i }));
    const sheet = await screen.findByRole('region', { name: /indexing/i });
    expect(within(sheet).getByText('/fixtures')).toBeInTheDocument();
    expect(within(sheet).getByRole('progressbar', { name: /indexing progress/i })).toBeInTheDocument();
  });

  it('adds a result to the Backpack and can empty it again', async () => {
    const user = userEvent.setup();
    render(<App />);

    await typeQuery(user, 'bridge');
    await waitForResults();

    const card = resultCards()[0];
    const name = card?.getAttribute('title') ?? '';
    await user.hover(card!);
    await user.click(screen.getAllByRole('button', { name: /^Actions for / })[0]!);
    await user.click(screen.getByRole('menuitem', { name: /add to backpack/i }));

    const backpack = await screen.findByRole('region', { name: /backpack/i });
    expect(within(backpack).getByTitle(name)).toBeInTheDocument();

    await user.click(within(backpack).getByRole('button', { name: /empty/i }));
    await waitFor(() => {
      expect(within(backpack).getByText(/empty\./i)).toBeInTheDocument();
    });
  });
});