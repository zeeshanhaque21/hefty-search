/**
 * Transport-shape regression tests for the real desktop adapter.
 *
 * These capture the EXACT payload that crosses the `@tauri-apps/api/core`
 * `invoke` boundary in production, so a wire regression fails here rather than
 * as an opaque "invalid args" from the Rust side.
 *
 * These assert envelope shape only. The payloads captured here are replayed
 * through the real Tauri command deserializer in
 * `.local/frontend-ipc/probe`, which is the native half of this proof.
 * Mocking `invoke` is not a native reproduction.
 */

import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { ImageSearchRequest } from '../../src/lib/backend';
import type { SearchRequest, SearchResponse, Settings } from '../../src/lib/types';

/**
 * Minimal ambient declarations for the capture emitter below.
 *
 * `@types/node` is installed but is not in this tsconfig's `types`, and the
 * root tsconfig is coordinator-owned, so this file declares only the two things
 * it actually touches rather than reaching outside its ownership to widen types.
 */
declare const process: { env: Record<string, string | undefined> };

const invoke = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }));

/** Import after the mocks so the adapter binds to the spy. */
const { tauriBackend } = await import('../../src/lib/tauriBackend');

interface Captured {
  command: string;
  args: Record<string, unknown>;
}

/**
 * Runs the adapter with a recording invoke and returns every call made.
 * The backend resolves with a stub; shape assertions read `captured`.
 */
async function capture(runs: Array<() => Promise<unknown>>): Promise<Captured[]> {
  const captured: Captured[] = [];
  invoke.mockImplementation(async (command: string, args: Record<string, unknown>) => {
    captured.push({ command, args });
    // Enough of a response for the adapter to read its documented field and
    // return without touching anything else.
    return { settings: {}, results: [], total: 0, tookMs: 0 };
  });
  for (const run of runs) await run();
  return captured;
}

const SEARCH_REQUEST: SearchRequest = {
  query: 'quarterly report',
  kind: 'document',
  sort: 'newest',
  folderId: 'folder-under-test',
  dateFrom: '2026-01-01T00:00:00Z',
  dateTo: '2026-02-01T00:00:00Z',
  limit: 25,
  offset: 5,
};

const IMAGE_REQUEST: ImageSearchRequest = {
  imagePath: '/tmp/does-not-exist.png',
  screenCapture: false,
  query: 'blue sky',
  limit: 10,
};

/** Full settings as the Rust `Settings` struct requires them. */
const FULL_SETTINGS: Settings = {
  theme: 'system',
  reducedMotion: false,
  indexingMode: 'manual',
  backpackEnabled: true,
  peopleEnabled: false,
  resultsPerGroup: 50,
};

beforeEach(() => {
  invoke.mockReset();
});

/**
 * Capture emitter for the native probe.
 *
 * Run with HEFTY_IPC_CAPTURE=<path> to record what the REAL adapter sends, so
 * the Rust probe replays production payloads instead of hand-written JSON that
 * could drift from the adapter. Skipped entirely when the flag is unset, so the
 * normal test run stays a pure assertion suite.
 *
 * This emits the adapter's CURRENT behaviour only. It cannot emit the
 * pre-fix flat-spread payloads, because the adapter no longer produces them;
 * those live in the probe as an explicitly-labelled historical regression
 * reproducer.
 */
describe.runIf(Boolean(process.env.HEFTY_IPC_CAPTURE))('ipc envelope capture', () => {
  it('records the payloads the adapter actually emits', async () => {
    const calls = await capture([
      () => tauriBackend.search(SEARCH_REQUEST),
      () => tauriBackend.imageSearch(IMAGE_REQUEST) as Promise<SearchResponse>,
      () => tauriBackend.getPreview('result-under-test'),
      () => tauriBackend.removeFolder('folder-under-test'),
      () => tauriBackend.renameFile('result-under-test', 'renamed.txt'),
      () => tauriBackend.updateSettings({ theme: 'dark' }),
    ]);

    const target = process.env.HEFTY_IPC_CAPTURE as string;
    const { writeFile } = await import('node:fs/promises' as string);
    await writeFile(
      target,
      `${JSON.stringify(
        {
          _generatedBy: 'tests/ui/tauriBackend.test.ts (HEFTY_IPC_CAPTURE)',
          _note: 'Emitted by the real src/lib/tauriBackend.ts adapter. Do not hand-edit.',
          search: calls[0],
          imageSearch: calls[1],
          getPreview: calls[2],
          removeFolder: calls[3],
          renameFile: calls[4],
          updateSettingsPartial: calls[5],
        },
        null,
        2,
      )}\n`,
      'utf8',
    );
  });
});

describe('search transport envelope', () => {
  it('wraps the request in a single `query` key, matching the Rust `query: SearchQuery` parameter', async () => {
    const [call] = await capture([() => tauriBackend.search(SEARCH_REQUEST)]);

    expect(call?.command).toBe('search');
    // `commands::search(state, query: SearchQuery)` deserializes a NAMED
    // argument. A spread payload puts `query: "quarterly report"` (a string)
    // where a `SearchQuery` object is required, so the string fails to
    // deserialize and the command never runs.
    expect(Object.keys(call?.args ?? {})).toEqual(['query']);
    expect(call?.args.query).toEqual(SEARCH_REQUEST);
  });

  it('never sends a bare string where the command expects an object', async () => {
    const [call] = await capture([() => tauriBackend.search({ query: 'plain' })]);

    expect(typeof call?.args.query).toBe('object');
    expect(call?.args.query).not.toBe('plain');
  });
});

describe('image search transport envelope', () => {
  it('wraps the request in a single `request` key, matching the Rust `request: ImageSearchQuery` parameter', async () => {
    const [call] = await capture([
      () => tauriBackend.imageSearch(IMAGE_REQUEST) as Promise<SearchResponse>,
    ]);

    expect(call?.command).toBe('image_search');
    // `commands::image_search(state, request: ImageSearchQuery)` deserializes a
    // NAMED argument, same failure mode as `search`.
    expect(Object.keys(call?.args ?? {})).toEqual(['request']);
    expect(call?.args.request).toEqual(IMAGE_REQUEST);
  });
});

describe('scalar-argument envelopes', () => {
  it('passes resultId as a named argument', async () => {
    const [call] = await capture([() => tauriBackend.getPreview('result-under-test')]);

    expect(call?.command).toBe('get_preview');
    expect(call?.args).toEqual({ resultId: 'result-under-test' });
  });

  it('passes folderId as a named camelCase argument', async () => {
    const [call] = await capture([() => tauriBackend.removeFolder('folder-under-test')]);

    expect(call?.command).toBe('remove_folder');
    expect(call?.args).toEqual({ folderId: 'folder-under-test' });
  });

  /**
   * `get_preview` now answers with the occurrence offset and the sealed frame
   * beside the source URL. Both are additive optional fields on the same command
   * with the same envelope: the adapter must hand them on untouched rather than
   * re-deriving, renaming or validating them, so what the backend measured is
   * what the player seeks to and what it shows.
   */
  it('hands back the occurrence offset and sealed frame unparsed', async () => {
    const sealedFrame = 'data:image/jpeg;base64,/9j/4AAQSkZJRgABAQ';
    invoke.mockImplementation(async () => ({
      id: 'fixture-7',
      path: '/fixtures/Movies/Trips/sunset-clip.mov',
      name: 'sunset-clip.mov',
      kind: 'video',
      // A timed id: the occurrence separator must survive as `%23`, undecoded.
      localUrl: 'hefty-media://localhost/abc123%230',
      timestampSeconds: 7.5,
      thumbnailUrl: sealedFrame,
    }));

    const preview = await tauriBackend.getPreview('fixture-7');

    expect(preview.timestampSeconds).toBe(7.5);
    expect(preview.thumbnailUrl).toBe(sealedFrame);
    expect(preview.localUrl).toBe('hefty-media://localhost/abc123%230');
  });

  it('leaves the offset and the frame absent rather than inventing zeroes', async () => {
    invoke.mockImplementation(async () => ({
      id: 'fixture-8',
      path: '/fixtures/Documents/Inbox/voice-memo-bridge.m4a',
      name: 'voice-memo-bridge.m4a',
      kind: 'audio',
      localUrl: 'hefty-media://localhost/fixture-8',
    }));

    const preview = await tauriBackend.getPreview('fixture-8');

    // Absent means the index recorded no occurrence. A `0` here would be a seek
    // the backend never asked for.
    expect(preview.timestampSeconds).toBeUndefined();
    expect(preview.thumbnailUrl).toBeUndefined();
  });

  it('passes paths as a named argument', async () => {
    const [call] = await capture([() => tauriBackend.addFolders(['/tmp/a', '/tmp/b'])]);

    expect(call?.command).toBe('add_folders');
    expect(call?.args).toEqual({ paths: ['/tmp/a', '/tmp/b'] });
  });
});

/**
 * `update_settings` partial patch: LANDED and proven natively.
 *
 * `commands::update_settings` now takes a typed `SettingsPatch` whose fields are
 * all optional, so the adapter forwards the partial unchanged and the backend
 * preserves every omitted value under the settings mutex. Omitted-value
 * preservation, explicit-`false` handling, the read-only `peopleSupported`
 * capability, persistence and concurrent-patch atomicity are proven against the
 * REAL production command wrappers in
 * scripts/verification/ipc-probe/tests/transport.rs.
 *
 * These two tests are the frontend half of that contract: the adapter must send
 * only the changed fields, and it must NOT achieve that by fetching
 * `get_state` and re-sending a full object, which would race the backend.
 */
describe('update_settings partial patch', () => {
  it('accepts a partial patch under a `settings` key', async () => {
    const [call] = await capture([() => tauriBackend.updateSettings({ theme: 'dark' })]);

    expect(call?.command).toBe('update_settings');
    expect(call?.args.settings).toEqual({ theme: 'dark' });
  });

  it('does not round-trip the whole authoritative settings object to patch one field', async () => {
    invoke.mockImplementation(async (command: string) => {
      if (command === 'get_state') return { settings: FULL_SETTINGS };
      return { settings: FULL_SETTINGS };
    });

    await tauriBackend.updateSettings({ theme: 'dark' });

    // A get_state + full merge would emit this second call. It must not.
    const getStateCalls = invoke.mock.calls.filter(([command]) => command === 'get_state');
    expect(getStateCalls).toHaveLength(0);
  });
});

/**
 * `get_state` gained the published-index generation as an additive optional field.
 *
 * The adapter reads state and nothing else, so the contract worth pinning is that
 * it neither renames, reorders, validates nor fills the field: the number the
 * backend reports is the number the panel compares, and a state without the field
 * stays without it rather than becoming 0. Regenerating the captured envelopes
 * would not add anything here, so the existing captures are untouched.
 */
describe('get_state published generation', () => {
  it('hands back the generation exactly as the backend reported it', async () => {
    invoke.mockImplementation(async () => ({
      folders: [],
      indexing: { status: 'completed', processed: 0, total: 0, elapsedSeconds: 0, filesPerSecond: 0, errors: [] },
      models: { ready: true, downloading: false, progress: 1, message: '' },
      settings: FULL_SETTINGS,
      errors: [],
      corpusRevision: 7,
    }));

    const state = await tauriBackend.getState();
    expect(state.corpusRevision).toBe(7);
  });

  it('leaves the generation absent rather than inventing a zero', async () => {
    invoke.mockImplementation(async () => ({
      folders: [],
      indexing: { status: 'completed', processed: 0, total: 0, elapsedSeconds: 0, filesPerSecond: 0, errors: [] },
      models: { ready: true, downloading: false, progress: 1, message: '' },
      settings: FULL_SETTINGS,
      errors: [],
    }));

    const state = await tauriBackend.getState();
    // A fabricated 0 would be indistinguishable from a real first publication.
    expect(state.corpusRevision).toBeUndefined();
  });
});