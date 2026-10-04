import { describe, expect, it } from 'vitest';

import {
  activeKindToken,
  applyKindCompletion,
  completeKindKind,
  parseQuery,
  readFilterToken,
  resolveKindAlias,
  setFilterToken,
  resolveSearchRequest,
} from '../../src/lib/query';

const NOW = Date.parse('2026-10-04T00:00:00Z');

describe('parseQuery', () => {
  it('keeps free text and strips known filters', () => {
    const parsed = parseQuery('bridge at dusk type:photo sort:newest', { now: NOW });
    expect(parsed.text).toBe('bridge at dusk');
    expect(parsed.filters.kind).toBe('photo');
    expect(parsed.filters.sort).toBe('newest');
    expect(parsed.errors).toEqual([]);
  });

  it('treats kind aliases as the same kind', () => {
    expect(parseQuery('type:pics').filters.kind).toBe('photo');
    expect(parseQuery('kind:pdf').filters.kind).toBe('document');
    expect(parseQuery('type:clips').filters.kind).toBe('video');
    expect(parseQuery('type:memos').filters.kind).toBe('audio');
  });

  it('leaves an unknown token as ordinary text', () => {
    const parsed = parseQuery('meet at 12:30 tomorrow');
    expect(parsed.text).toBe('meet at 12:30 tomorrow');
    expect(parsed.filters.kind).toBeUndefined();
  });

  it('reports a bad type instead of searching for it', () => {
    const parsed = parseQuery('type:phooo');
    expect(parsed.filters.kind).toBeUndefined();
    expect(parsed.errors[0]).toContain('Unknown type');
  });

  it('parses absolute and relative dates', () => {
    expect(parseQuery('after:2026-01-31', { now: NOW }).filters.dateFrom).toBe('2026-01-31T00:00:00.000Z');
    expect(parseQuery('after:30d', { now: NOW }).filters.dateFrom).toBe('2026-09-04T00:00:00.000Z');
    expect(parseQuery('before:2025', { now: NOW }).filters.dateTo).toBe('2025-01-01T00:00:00.000Z');
  });

  it('rejects an unreadable date with a usable hint', () => {
    const parsed = parseQuery('after:soonish');
    expect(parsed.filters.dateFrom).toBeUndefined();
    expect(parsed.errors[0]).toContain('2026-01-31');
  });

  it('clamps limit into a sane range', () => {
    expect(parseQuery('limit:25').filters.limit).toBe(25);
    expect(parseQuery('limit:99999').filters.limit).toBeUndefined();
    expect(parseQuery('limit:0').filters.limit).toBeUndefined();
  });

  it('detects command mode', () => {
    expect(parseQuery('/help').commandMode).toBe(true);
    expect(parseQuery('  /theme dark').commandMode).toBe(true);
    expect(parseQuery('help').commandMode).toBe(false);
  });
});

describe('kind completion', () => {
  it('finds the active token at the caret', () => {
    expect(activeKindToken('bridge type:ph', 14)).toEqual({ key: 'type', value: 'ph' });
    expect(activeKindToken('bridge type:ph', 7)).toBeNull();
    expect(activeKindToken('bridge', 6)).toBeNull();
  });

  it('completes a prefix into a real kind', () => {
    expect(completeKindKind('pho')).toEqual(['photo']);
    expect(completeKindKind('doc')).toEqual(['document']);
    expect(completeKindKind('zzz')).toEqual([]);
    const applied = applyKindCompletion('bridge type:ph', 14, 'photo');
    expect(applied).toEqual({ text: 'bridge type:photo', caret: 17 });
  });

  it('resolves aliases', () => {
    expect(resolveKindAlias('Photos')).toBe('photo');
    expect(resolveKindAlias('nope')).toBeNull();
  });
});

describe('filter tokens', () => {
  it('round trips a slot through the query text', () => {
    const next = setFilterToken('bridge', 'kind', 'video');
    expect(readFilterToken(next, 'kind')).toBe('video');
    const cleared = setFilterToken(next, 'kind', null);
    expect(readFilterToken(cleared, 'kind')).toBeNull();
    expect(cleared).toBe('bridge');
  });

  it('replaces rather than duplicating a token', () => {
    const once = setFilterToken('type:photo bridge', 'kind', 'video');
    const twice = setFilterToken(once, 'kind', 'audio');
    // The canonical spelling is written every time, so exactly one token exists.
    expect(twice.match(/type:/g)).toHaveLength(1);
    expect(twice.match(/kind:/g)).toBeNull();
    expect(readFilterToken(twice, 'kind')).toBe('audio');
  });

  it('rewrites a non-canonical alias into the canonical spelling', () => {
    expect(setFilterToken('bridge kind:photo', 'kind', 'video')).toBe('bridge type:video');
    expect(setFilterToken('bridge folder:Pictures', 'folderTerm', 'Documents')).toBe('bridge in:Documents');
    expect(setFilterToken('bridge since:7d', 'dateFrom', '30d')).toBe('bridge after:30d');
  });

  it('removes either alias', () => {
    expect(setFilterToken('bridge kind:photo', 'kind', null)).toBe('bridge');
    expect(setFilterToken('bridge in:Photos sort:name', 'folderTerm', null)).toBe('bridge sort:name');
  });
});

describe('resolveSearchRequest', () => {
  it('only sends filters the backend understands', () => {
    const parsed = parseQuery('bridge type:photo sort:name after:30d limit:10', { now: NOW });
    const request = resolveSearchRequest(parsed).request;
    expect(request).toEqual({
      query: 'bridge',
      kind: 'photo',
      sort: 'name',
      dateFrom: '2026-09-04T00:00:00.000Z',
      limit: 10,
    });
    expect(request.folderId).toBeUndefined();
    expect(request.dateTo).toBeUndefined();
  });

  it('uses caller paging as a default', () => {
    const request = resolveSearchRequest(parseQuery('bridge'), { limit: 8, offset: 16 }).request;
    expect(request.limit).toBe(8);
    expect(request.offset).toBe(16);
  });

  it('lets an explicit limit token beat the default', () => {
    expect(resolveSearchRequest(parseQuery('bridge limit:3'), { limit: 99 }).request.limit).toBe(3);
  });

  it('does not need folders when no folder token was typed', () => {
    const resolved = resolveSearchRequest(parseQuery('bridge type:photo'));
    expect(resolved.errors).toEqual([]);
    expect(resolved.request.folderId).toBeUndefined();
  });
});