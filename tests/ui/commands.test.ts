import { describe, expect, it, vi } from 'vitest';

import { COMMANDS, commandArgFragment, parseCommandLine, renderHelp, suggestCommands } from '../../src/lib/commands';
import type { CommandHost } from '../../src/lib/commands';
import { emptyAppState } from '../../src/lib/fixtureBackend';

function makeHost(): CommandHost & { notices: Array<{ message: string; tone?: string }> } {
  const notices: Array<{ message: string; tone?: string }> = [];
  const host: CommandHost = {
    backend: {} as CommandHost['backend'],
    state: emptyAppState(),
    notify(message, tone) {
      notices.push({ message, tone });
    },
    clearQuery: vi.fn(),
    setQuery: vi.fn(),
    runSearch: vi.fn(),
    openSettings: vi.fn(),
    openIndexing: vi.fn(),
    toggleBackpack: vi.fn(),
    setBackpackVisible: vi.fn(),
    togglePreview: vi.fn(),
    setPreviewOpen: vi.fn(),
    closePanel: vi.fn(),
    setTheme: vi.fn(async () => {}),
    setReducedMotion: vi.fn(async () => {}),
    setPeopleEnabled: vi.fn(async () => {}),
    setIndexingMode: vi.fn(async () => {}),
    refreshState: vi.fn(async () => {}),
    addFoldersViaPicker: vi.fn(async () => {}),
    applyState: vi.fn(),
    backendSupportsPeople: () => false,
  };
  return Object.assign(host, { notices });
}

describe('command registry', () => {
  it('has unique names', () => {
    const names = COMMANDS.map((command) => command.name);
    expect(new Set(names).size).toBe(names.length);
  });

  it('documents every command it advertises', () => {
    const help = renderHelp();
    for (const command of COMMANDS) {
      expect(help).toContain(`/${command.name}`);
      expect(help).toContain(command.summary);
    }
  });

  it('parses a command line into a known spec', () => {
    const parsed = parseCommandLine('/theme dark');
    expect(parsed?.name).toBe('theme');
    expect(parsed?.args).toEqual(['dark']);
    expect(parsed?.spec?.name).toBe('theme');
  });

  it('keeps an unknown command unknown instead of guessing', () => {
    const parsed = parseCommandLine('/nope now');
    expect(parsed?.spec).toBeNull();
    expect(parsed?.args).toEqual(['now']);
  });

  it('ignores text that is not a command', () => {
    expect(parseCommandLine('bridge')).toBeNull();
    expect(parseCommandLine('   ')).toBeNull();
    expect(parseCommandLine('/')).toBeNull();
  });
});

describe('suggestions', () => {
  it('offers nothing for a normal query', () => {
    expect(suggestCommands('bridge')).toEqual([]);
  });

  it('prefix matches first', () => {
    const labels = suggestCommands('/th').map((entry) => entry.label);
    expect(labels[0]).toBe('/theme');
    expect(suggestCommands('/elp').map((entry) => entry.label)).toEqual(['/help']);
  });

  it('falls back to substring matches', () => {
    const labels = suggestCommands('/zz').map((entry) => entry.label);
    expect(labels).toEqual([]);
    expect(suggestCommands('/pause').map((entry) => entry.label)).toEqual(['/pause']);
  });

  it('adds a trailing space only when the command takes arguments', () => {
    expect(suggestCommands('/theme').map((entry) => entry.insert)).toContain('/theme ');
    expect(suggestCommands('/help').map((entry) => entry.insert)).toContain('/help');
  });

  it('reports the argument fragment being typed', () => {
    expect(commandArgFragment('/theme da')).toEqual({ name: 'theme', fragment: 'da', caretStart: 7 });
  });
});

describe('running commands', () => {
  it('validates the theme argument', async () => {
    const host = makeHost();
    const theme = COMMANDS.find((command) => command.name === 'theme');
    await theme?.run(host, ['dark']);
    expect(host.setTheme).toHaveBeenCalledWith('dark');

    const bad = makeHost();
    await theme?.run(bad, ['purple']);
    expect(bad.setTheme).not.toHaveBeenCalled();
    expect(bad.notices[0]?.tone).toBe('error');
  });

  it('refuses to enable people search while the backend lacks it', async () => {
    const host = makeHost();
    const people = COMMANDS.find((command) => command.name === 'people');
    await people?.run(host, ['on']);
    expect(host.setPeopleEnabled).not.toHaveBeenCalled();
    expect(host.notices[0]?.message).toContain('not available');
  });

  it('clears the query for /clear', async () => {
    const host = makeHost();
    await COMMANDS.find((command) => command.name === 'clear')?.run(host, []);
    expect(host.clearQuery).toHaveBeenCalled();
    expect(host.runSearch).toHaveBeenCalled();
  });

  it('searches for the rest of the line for /search', async () => {
    const host = makeHost();
    await COMMANDS.find((command) => command.name === 'search')?.run(host, ['bridge', 'at', 'dusk']);
    expect(host.setQuery).toHaveBeenCalledWith('bridge at dusk');
  });

  it('publishes /help from the registry', async () => {
    const host = makeHost();
    await COMMANDS.find((command) => command.name === 'help')?.run(host, []);
    expect(host.notices[0]?.message).toContain('/prepare-models');
  });
});