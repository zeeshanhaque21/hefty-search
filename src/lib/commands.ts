/**
 * The slash command registry.
 *
 * One table is the only source of truth: suggestions, the `/help` text and the
 * Tab completion list are all derived from it, so the panel can never advertise
 * a command the parser cannot run.
 */

import type { Backend } from './backend';
import type { AppState } from './types';

export interface CommandHost {
  backend: Backend;
  state: AppState;
  notify(message: string, tone?: 'info' | 'error'): void;
  clearQuery(): void;
  setQuery(text: string): void;
  runSearch(): void;
  openSettings(): void;
  openIndexing(): void;
  toggleBackpack(): void;
  setBackpackVisible(visible: boolean): void;
  togglePreview(): void;
  setPreviewOpen(open: boolean): void;
  closePanel(): void;
  setTheme(theme: 'light' | 'dark' | 'system'): Promise<void>;
  setReducedMotion(reduced: boolean): Promise<void>;
  setPeopleEnabled(enabled: boolean): Promise<void>;
  setIndexingMode(mode: 'watch' | 'manual'): Promise<void>;
  refreshState(): Promise<void>;
  addFoldersViaPicker(): Promise<void>;
  applyState(state: AppState): void;
  /** False until the backend exposes a people-search surface. */
  backendSupportsPeople(): boolean;
}

export interface CommandSpec {
  name: string;
  args?: string;
  summary: string;
  group: 'index' | 'search' | 'view' | 'help';
  run(host: CommandHost, args: string[]): Promise<void>;
}

const ON_OFF = { on: true, off: false } as const;

function boolArg(args: string[]): boolean | null {
  const value = (args[0] ?? '').toLowerCase();
  if (value in ON_OFF) return ON_OFF[value as keyof typeof ON_OFF];
  return null;
}

export const COMMANDS: readonly CommandSpec[] = [
  {
    name: 'help',
    summary: 'List every command this panel understands.',
    group: 'help',
    async run(host) {
      host.notify(renderHelp(), 'info');
    },
  },
  {
    name: 'clear',
    summary: 'Clear the search field and its filters.',
    group: 'search',
    async run(host) {
      host.clearQuery();
      host.runSearch();
    },
  },
  {
    name: 'search',
    args: '<text>',
    summary: 'Search for text, for example /search bridge at dusk.',
    group: 'search',
    async run(host, args) {
      const text = args.join(' ').trim();
      if (!text) {
        host.notify('Nothing to search for.', 'error');
        return;
      }
      host.setQuery(text);
      host.runSearch();
    },
  },
  {
    name: 'index',
    summary: 'Choose folders to add to the index.',
    group: 'index',
    async run(host) {
      await host.addFoldersViaPicker();
    },
  },
  {
    name: 'folders',
    summary: 'Show indexed folders and their status.',
    group: 'index',
    async run(host) {
      host.openIndexing();
    },
  },
  {
    name: 'pause',
    summary: 'Pause indexing.',
    group: 'index',
    async run(host) {
      host.applyState(await host.backend.pauseIndexing());
      host.notify('Indexing paused.');
    },
  },
  {
    name: 'resume',
    summary: 'Resume indexing.',
    group: 'index',
    async run(host) {
      host.applyState(await host.backend.resumeIndexing());
      host.notify('Indexing resumed.');
    },
  },
  {
    name: 'models',
    summary: 'Show embedding model readiness.',
    group: 'index',
    async run(host) {
      const status = await host.backend.getModelStatus();
      host.notify(
        status.ready
          ? 'Models ready. Semantic and lexical search are both available.'
          : status.message || 'Models are not ready yet.',
        status.ready ? 'info' : 'error',
      );
    },
  },
  {
    name: 'prepare-models',
    summary: 'Download and verify the embedding models.',
    group: 'index',
    async run(host) {
      host.notify('Preparing models. Progress appears in the panel.');
      const status = await host.backend.prepareModels();
      await host.refreshState();
      host.notify(
        status.ready ? 'Models prepared.' : status.message || 'Model preparation did not finish.',
        status.ready ? 'info' : 'error',
      );
    },
  },
  {
    name: 'settings',
    summary: 'Open settings.',
    group: 'view',
    async run(host) {
      host.openSettings();
    },
  },
  {
    name: 'theme',
    args: '<light|dark|system>',
    summary: 'Switch appearance.',
    group: 'view',
    async run(host, args) {
      const theme = (args[0] ?? '').toLowerCase();
      if (theme !== 'light' && theme !== 'dark' && theme !== 'system') {
        host.notify('theme: needs light, dark or system.', 'error');
        return;
      }
      await host.setTheme(theme);
      host.notify(`Theme set to ${theme}.`);
    },
  },
  {
    name: 'motion',
    args: '<on|off>',
    summary: 'Turn interface animation on or off.',
    group: 'view',
    async run(host, args) {
      const reduced = boolArg(args);
      if (reduced === null) {
        host.notify('motion: needs on or off.', 'error');
        return;
      }
      await host.setReducedMotion(!reduced);
      host.notify(`Animation ${reduced ? 'on' : 'off'}.`);
    },
  },
  {
    name: 'backpack',
    args: '[show|hide]',
    summary: 'Show or hide the Backpack shelf.',
    group: 'view',
    async run(host, args) {
      if (args.length === 0) {
        host.toggleBackpack();
        return;
      }
      const visible = boolArg(args);
      if (visible === null) {
        host.notify('backpack: needs show or hide.', 'error');
        return;
      }
      host.setBackpackVisible(visible);
    },
  },
  {
    name: 'people',
    args: '<on|off>',
    summary: 'Opt in to people search. Needs backend support.',
    group: 'search',
    async run(host, args) {
      const enabled = boolArg(args);
      if (enabled === null) {
        host.notify('people: needs on or off.', 'error');
        return;
      }
      if (enabled && !host.backendSupportsPeople()) {
        host.notify('People search is not available in this build.', 'error');
        return;
      }
      await host.setPeopleEnabled(enabled);
      host.notify(enabled ? 'People search enabled.' : 'People search disabled.');
    },
  },
  {
    name: 'preview',
    args: '[on|off]',
    summary: 'Open or close the preview pane.',
    group: 'view',
    async run(host, args) {
      if (args.length === 0) {
        host.togglePreview();
        return;
      }
      const on = boolArg(args);
      if (on === null) {
        host.notify('preview: needs on or off.', 'error');
        return;
      }
      host.setPreviewOpen(on);
    },
  },
  {
    name: 'close',
    summary: 'Hide the panel.',
    group: 'view',
    async run(host) {
      host.closePanel();
    },
  },
];

const GROUP_TITLES: Record<CommandSpec['group'], string> = {
  search: 'Searching',
  index: 'Index and models',
  view: 'Panel',
  help: 'Help',
};

/** Built from the registry, so `/help` can never drift from reality. */
export function renderHelp(): string {
  const groups: Array<CommandSpec['group']> = ['search', 'index', 'view', 'help'];
  return groups
    .map((group) => {
      const lines = COMMANDS.filter((command) => command.group === group).map(
        (command) => `  /${command.name}${command.args ? ` ${command.args}` : ''} - ${command.summary}`,
      );
      return [GROUP_TITLES[group], ...lines].join('\n');
    })
    .join('\n\n');
}

export interface ParsedCommandLine {
  name: string;
  args: string[];
  spec: CommandSpec | null;
}

/** Splits `/name rest of args`. Returns null when the line is not a command. */
export function parseCommandLine(raw: string): ParsedCommandLine | null {
  const trimmed = raw.trim();
  if (!trimmed.startsWith('/')) return null;
  const withoutSlash = trimmed.slice(1);
  const [head = '', ...args] = withoutSlash.split(/\s+/);
  const name = (head ?? '').toLowerCase();
  if (!name) return null;
  const spec = COMMANDS.find((command) => command.name === name) ?? null;
  return { name, args: args.filter(Boolean), spec };
}

export interface Suggestion {
  /** Text to insert, including the leading slash. */
  insert: string;
  label: string;
  detail: string;
  command: CommandSpec;
}

/** Prefix-first, then substring, so `the` still finds `/theme`. */
export function suggestCommands(raw: string): Suggestion[] {
  const trimmed = raw.trimStart();
  if (!trimmed.startsWith('/')) return [];
  const body = trimmed.slice(1);
  const head = (body.split(/\s+/)[0] ?? '').toLowerCase();
  const needle = head;

  const starts: CommandSpec[] = [];
  const contains: CommandSpec[] = [];
  for (const command of COMMANDS) {
    if (!needle) starts.push(command);
    else if (command.name.startsWith(needle)) starts.push(command);
    else if (command.name.includes(needle)) contains.push(command);
  }

  return [...starts, ...contains].slice(0, 12).map((command) => ({
    insert: command.args ? `/${command.name} ` : `/${command.name}`,
    label: `/${command.name}`,
    detail: command.summary,
    command,
  }));
}

/** Tokens typed so far, used to highlight the argument being completed. */
export function commandArgFragment(raw: string): { name: string; fragment: string; caretStart: number } {
  const trimmed = raw.trimStart();
  const body = trimmed.slice(1);
  const [name = '', ...rest] = body.split(/\s+/);
  const fragment = rest.join(' ');
  const caretStart = trimmed.length - fragment.length;
  return { name: (name ?? '').toLowerCase(), fragment, caretStart };
}