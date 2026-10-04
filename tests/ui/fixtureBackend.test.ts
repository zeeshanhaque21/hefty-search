import { afterEach, describe, expect, it } from 'vitest';

import { createFixtureBackend, filterFixtures } from '../../src/lib/fixtureBackend';
import { FIXTURE_RESULTS } from '../../src/lib/fixtures';
import { BackendError } from '../../src/lib/types';

describe('fixture backend', () => {
  it('is labelled synthetic so the UI can say so', () => {
    const backend = createFixtureBackend();
    expect(backend.synthetic).toBe(true);
    expect(backend.id).toBe('fixture');
  });

  it('refuses to fake the native folder picker', async () => {
    const backend = createFixtureBackend();
    await expect(backend.pickFolders()).rejects.toBeInstanceOf(BackendError);
  });

  it('rejects a preview for an id it does not know', async () => {
    const backend = createFixtureBackend();
    await expect(backend.getPreview('nope')).rejects.toThrow(/No indexed record/);
  });

  it('adds and removes folders in its own state', async () => {
    const backend = createFixtureBackend();
    const added = await backend.addFolders(['/tmp/one']);
    expect(added.folders.some((folder) => folder.path === '/tmp/one')).toBe(true);
    const target = added.folders.find((folder) => folder.path === '/tmp/one');
    expect(target).toBeDefined();
    const removed = await backend.removeFolder(target?.id ?? '');
    expect(removed.folders.some((folder) => folder.id === target?.id)).toBe(false);
  });

  it('pauses and resumes indexing', async () => {
    const backend = createFixtureBackend();
    expect((await backend.pauseIndexing()).indexing.status).toBe('paused');
    expect((await backend.resumeIndexing()).indexing.status).toBe('running');
  });

  it('keeps settings it was given', async () => {
    const backend = createFixtureBackend();
    const saved = await backend.updateSettings({ theme: 'light', reducedMotion: true });
    expect(saved.theme).toBe('light');
    expect(saved.reducedMotion).toBe(true);
    expect((await backend.getState()).settings.theme).toBe('light');
  });

  it('prepares models to a ready state', async () => {
    const backend = createFixtureBackend();
    const status = await backend.prepareModels();
    expect(status.ready).toBe(true);
    expect(status.progress).toBe(1);
  });

  /**
   * The synthetic corpus is fixed, so its published generation is a constant 0.
   * That is the whole point: nothing here advances it on a timer or on a poll, so
   * a passing test can never be explained by a fixture pretending to be a
   * republishing indexer. Tests that need a moving generation drive it through a
   * controlled `getState` instead.
   */
  it('reports a constant published generation and never advances it on its own', async () => {
    const backend = createFixtureBackend();
    expect((await backend.getState()).corpusRevision).toBe(0);

    await backend.addFolders(['/fixtures/extra']);
    await backend.prepareModels();
    await backend.search({ query: 'bridge' });
    expect((await backend.getState()).corpusRevision).toBe(0);
  });
});

/**
 * `?fixtureMedia=1` points two synthetic results at the project's own real media
 * fixture so the browser player can be exercised against real bytes. It is off
 * unless asked for, so a plain checkout previews metadata only and says so.
 */
describe('fixture backend real media seam', () => {
  const VIDEO_ID = 'fixture-7';
  const AUDIO_ID = 'fixture-8';
  const PHOTO_ID = 'fixture-0';

  afterEach(() => {
    window.history.replaceState({}, '', '/');
  });

  it('answers metadata only unless the flag is set', async () => {
    const preview = await createFixtureBackend().getPreview(VIDEO_ID);
    expect(preview.localUrl).toMatch(/^data:image\//);
    expect(preview.thumbnailUrl).toBeUndefined();
  });

  it('serves the real clip for the video result and keeps its own offset', async () => {
    window.history.replaceState({}, '', '/?fixtureMedia=1');
    const preview = await createFixtureBackend().getPreview(VIDEO_ID);
    expect(preview.localUrl).toContain('/.local/media-fixture/clip-001.mp4');
    // The offset is the one the synthetic index already carried, not invented.
    expect(preview.timestampSeconds).toBe(7.5);
    expect(preview.thumbnailUrl).toContain('frame-7.5s.jpg');
    // The duration is deliberately absent: the browser reports its own.
    expect(preview.durationSeconds).toBeUndefined();
  });

  it('serves the real audio with no poster', async () => {
    window.history.replaceState({}, '', '/?fixtureMedia=1');
    const preview = await createFixtureBackend().getPreview(AUDIO_ID);
    expect(preview.localUrl).toContain('/.local/media-fixture/audio-001.wav');
    expect(preview.thumbnailUrl).toBeUndefined();
  });

  it('leaves photos and documents exactly as they were', async () => {
    window.history.replaceState({}, '', '/?fixtureMedia=1');
    const preview = await createFixtureBackend().getPreview(PHOTO_ID);
    expect(preview.kind).toBe('photo');
    expect(preview.localUrl).toMatch(/^data:image\//);
  });
});

describe('filterFixtures', () => {
  it('narrows by free text', () => {
    const response = filterFixtures({ query: 'bridge' });
    expect(response.results.length).toBeGreaterThan(1);
    // Fixtures also match on their own vocabulary, so a hit can be a harbour
    // file rather than one literally named "bridge". A file matching nothing in
    // the query must never come back.
    expect(
      response.results.every((result) => /bridge|harbour/i.test(`${result.name} ${result.snippet}`)),
    ).toBe(true);
  });

  it('narrows by kind', () => {
    const response = filterFixtures({ query: '', kind: 'document' });
    expect(response.results.every((result) => result.kind === 'document')).toBe(true);
  });

  it('narrows by date window', () => {
    const response = filterFixtures({ query: '', dateFrom: '2026-07-01T00:00:00Z' });
    expect(response.results.every((result) => (result.modifiedAt ?? '') >= '2026-07-01')).toBe(true);
  });

  it('narrows by folder', () => {
    const response = filterFixtures({ query: '', folderId: 'does-not-exist' });
    expect(response.results).toHaveLength(0);
  });

  it('sorts by name and by date', () => {
    const byName = filterFixtures({ query: '', sort: 'name' }).results.map((result) => result.name);
    expect([...byName].sort((a, b) => a.localeCompare(b))).toEqual(byName);

    const newest = filterFixtures({ query: '', sort: 'newest' }).results.map((result) => result.modifiedAt ?? '');
    expect(newest).toEqual([...newest].sort().reverse());
  });

  it('reports totals and semantic readiness', () => {
    const response = filterFixtures({ query: '' });
    expect(response.total).toBe(FIXTURE_RESULTS.length);
    expect(response.semanticReady).toBe(true);
    expect(response.query).toBe('');
  });

  it('keeps scores inside the ranking range', () => {
    for (const result of filterFixtures({ query: 'bridge harbour dusk water' }).results) {
      expect(result.score).toBeGreaterThan(0);
      expect(result.score).toBeLessThanOrEqual(1);
    }
  });
});