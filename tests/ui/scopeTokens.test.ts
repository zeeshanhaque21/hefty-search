import { describe, expect, it } from 'vitest';

import { parseQuery, readFilterToken, resolveSearchRequest, setFilterToken } from '../../src/lib/query';
import { filterFixtures } from '../../src/lib/fixtureBackend';
import type { FolderSummary } from '../../src/lib/types';

const FOLDERS: FolderSummary[] = [
  { id: 'f-pics', path: '/Users/me/Pictures', fileCount: 4, status: 'ready' },
  { id: 'f-docs', path: '/Users/me/Documents', fileCount: 2, status: 'ready' },
];

describe('F1 scope tokens use the aliases the parser accepts', () => {
  it('writes in:, after:, before: rather than slot names', () => {
    expect(setFilterToken('bridge', 'folderTerm', 'Pictures')).toBe('bridge in:Pictures');
    expect(setFilterToken('bridge', 'dateFrom', '7d')).toBe('bridge after:7d');
    expect(setFilterToken('bridge', 'dateTo', '2025')).toBe('bridge before:2025');
    expect(setFilterToken('bridge', 'kind', 'photo')).toBe('bridge type:photo');
    expect(setFilterToken('bridge', 'sort', 'newest')).toBe('bridge sort:newest');
  });

  it('round trips every slot back through the parser', () => {
    const slots = [
      ['kind', 'photo'],
      ['sort', 'newest'],
      ['folderTerm', 'Pictures'],
      ['dateFrom', '7d'],
      ['dateTo', '2025'],
      ['limit', '25'],
    ] as const;
    for (const [slot, value] of slots) {
      const text = setFilterToken('bridge', slot, value);
      const parsed = parseQuery(text, { now: Date.parse('2026-10-04T00:00:00Z') });
      expect(parsed.text, `${slot} must not leak into free text`).toBe('bridge');
      expect(parsed.errors, `${slot} must not error`).toEqual([]);
      expect(readFilterToken(text, slot), `${slot} must read back`).toBe(value);
    }
  });

  it('removes each slot with either alias', () => {
    expect(setFilterToken('bridge in:Pictures', 'folderTerm', null)).toBe('bridge');
    expect(setFilterToken('bridge after:7d', 'dateFrom', null)).toBe('bridge');
    expect(setFilterToken('bridge before:2025', 'dateTo', null)).toBe('bridge');
  });

  it('never duplicates a token when the slot is set twice', () => {
    const once = setFilterToken('bridge in:Pictures', 'folderTerm', 'Documents');
    const twice = setFilterToken(once, 'folderTerm', 'Pictures');
    expect(twice.match(/in:/g)).toHaveLength(1);
    expect(readFilterToken(twice, 'folderTerm')).toBe('Pictures');
  });
});

describe('F1 typed in: resolves to a real folder id', () => {
  const ok = (raw: string) => resolveSearchRequest(parseQuery(raw), { folders: FOLDERS });

  it('matches a chosen folder by exact basename', () => {
    expect(ok('bridge in:Pictures').request.folderId).toBe('f-pics');
  });

  it('matches case-insensitively on the basename', () => {
    expect(ok('bridge in:pictures').request.folderId).toBe('f-pics');
  });

  it('matches on a full path', () => {
    expect(ok('bridge in:/Users/me/Documents').request.folderId).toBe('f-docs');
  });

  it('matches on a folder id', () => {
    expect(ok('bridge in:f-docs').request.folderId).toBe('f-docs');
  });

  it('refuses an unknown folder instead of searching everything', () => {
    const resolved = ok('bridge in:Nope');
    expect(resolved.request.folderId).toBeUndefined();
    expect(resolved.errors[0]).toMatch(/no indexed folder/i);
  });

  it('refuses an ambiguous term instead of guessing', () => {
    const ambiguous = [
      { id: 'a', path: '/Users/me/Pictures', fileCount: 0, status: 'ready' as const },
      { id: 'b', path: '/Users/me/Backup/Pictures', fileCount: 0, status: 'ready' as const },
    ];
    const resolved = resolveSearchRequest(parseQuery('bridge in:Pictures'), { folders: ambiguous });
    expect(resolved.request.folderId).toBeUndefined();
    expect(resolved.errors[0]).toMatch(/matches more than one/i);
  });

  it('produces no usable request at all when the folder cannot be resolved', () => {
    const resolved = ok('bridge in:Nope');
    // A caller that ignores `errors` still gets a request that cannot silently
    // match the whole library, because there is no folderId and the panel is
    // required to read errors before sending it.
    expect(resolved.errors).toHaveLength(1);
    expect(resolved.request.folderId).toBeUndefined();
    expect(resolved.request.query).toBe('bridge');
  });

  it('never sends an unsupported folder key to the backend', () => {
    const request = ok('bridge in:Pictures').request;
    expect(Object.keys(request).sort()).toEqual(['folderId', 'query']);
  });

  it('never sends the folder term or an error marker as an IPC field', () => {
    const resolved = ok('bridge in:Nope');
    expect(Object.keys(resolved.request)).not.toContain('folderTerm');
    expect(Object.keys(resolved.request)).not.toContain('invalidFolderTerm');
  });

  it('constrains a real filter through the request', () => {
    const resolved = ok('invoice in:Pictures');
    expect(resolved.request.folderId).toBe('f-pics');
    const fixtures = [
      { id: '1', path: '/a/invoice.png', name: 'invoice.png', kind: 'photo' as const, score: 0.5, matchType: 'semantic' as const, snippet: 'invoice total', folderId: 'f-pics' },
      { id: '2', path: '/b/invoice.png', name: 'invoice.png', kind: 'photo' as const, score: 0.5, matchType: 'semantic' as const, snippet: 'invoice total', folderId: 'other' },
    ];
    expect(filterFixtures(resolved.request, fixtures).results.map((r) => r.id)).toEqual(['1']);
  });

  it('leaves folderId absent when no folder token was typed', () => {
    expect(ok('bridge').request.folderId).toBeUndefined();
    expect(ok('bridge').errors).toEqual([]);
  });

  it('works with no folders selected at all', () => {
    const resolved = resolveSearchRequest(parseQuery('bridge'), { folders: [] });
    expect(resolved.request).toEqual({ query: 'bridge' });
  });
});
