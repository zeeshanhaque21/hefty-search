import { describe, expect, it } from 'vitest';

import { columnsForWidth, findRowIndex, flattenGroups, groupByKind, moveCursor } from '../../src/lib/results';
import type { SearchResult } from '../../src/lib/types';

function result(id: string, kind: SearchResult['kind'], score = 0.5): SearchResult {
  return {
    id,
    path: `/library/${id}`,
    name: `${id}.bin`,
    kind,
    score,
    matchType: 'semantic',
    snippet: '',
  };
}

describe('groupByKind', () => {
  it('uses the fixed photo, video, audio, document order regardless of input order', () => {
    const groups = groupByKind([
      result('d1', 'document'),
      result('a1', 'audio'),
      result('v1', 'video'),
      result('p1', 'photo'),
      result('p2', 'photo'),
    ]);
    expect(groups.map((group) => group.kind)).toEqual(['photo', 'video', 'audio', 'document']);
    expect(groups[0]?.items.map((item) => item.id)).toEqual(['p1', 'p2']);
  });

  it('drops empty groups', () => {
    expect(groupByKind([result('p1', 'photo')]).map((group) => group.kind)).toEqual(['photo']);
    expect(groupByKind([])).toEqual([]);
  });
});

describe('flattenGroups', () => {
  it('keeps group and item positions for the keyboard', () => {
    const rows = flattenGroups(groupByKind([result('p1', 'photo'), result('v1', 'video'), result('p2', 'photo')]));
    expect(rows.map((row) => row.result.id)).toEqual(['p1', 'p2', 'v1']);
    expect(rows[2]).toMatchObject({ groupIndex: 1, itemIndex: 0 });
    expect(findRowIndex(rows, 'p2')).toBe(1);
    expect(findRowIndex(rows, 'nope')).toBe(-1);
    expect(findRowIndex(rows, null)).toBe(-1);
  });
});

describe('moveCursor', () => {
  const total = 7;

  it('steps one at a time and clamps at both ends', () => {
    expect(moveCursor(0, total, 'next', 4)).toBe(1);
    expect(moveCursor(6, total, 'next', 4)).toBe(6);
    expect(moveCursor(0, total, 'previous', 4)).toBe(0);
  });

  it('jumps a row and clamps past the end', () => {
    expect(moveCursor(0, total, 'row-next', 4)).toBe(4);
    expect(moveCursor(5, total, 'row-next', 4)).toBe(6);
    expect(moveCursor(5, total, 'row-previous', 4)).toBe(1);
  });

  it('lands on the first result whatever the move when nothing was selected', () => {
    expect(moveCursor(-1, total, 'next', 4)).toBe(0);
    expect(moveCursor(-1, total, 'previous', 4)).toBe(0);
    expect(moveCursor(-1, total, 'row-next', 4)).toBe(0);
  });

  it('reports no cursor for an empty list', () => {
    expect(moveCursor(0, 0, 'next', 4)).toBe(-1);
  });
});

describe('columnsForWidth', () => {
  it('counts how many cards fit in a row', () => {
    // 152 wide cards with 16 gaps: 152, 320, 488, 656
    expect(columnsForWidth(660, 152, 16)).toBe(4);
    expect(columnsForWidth(320, 152, 16)).toBe(2);
    expect(columnsForWidth(100, 152, 16)).toBe(1);
  });

  it('never reports zero columns', () => {
    expect(columnsForWidth(400, 0, 16)).toBe(1);
  });
});