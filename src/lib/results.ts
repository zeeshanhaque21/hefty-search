/** Puts results into the fixed kind order the panel renders. */

import type { FileKind, SearchResult } from './types';
import { FILE_KINDS } from './types';

export interface ResultGroup {
  kind: FileKind;
  items: SearchResult[];
}

export function groupByKind(results: readonly SearchResult[]): ResultGroup[] {
  const groups: ResultGroup[] = FILE_KINDS.map((kind) => ({ kind, items: [] }));
  for (const result of results) {
    const group = groups.find((entry) => entry.kind === result.kind);
    if (group) group.items.push(result);
    else groups.push({ kind: result.kind, items: [result] });
  }
  return groups.filter((group) => group.items.length > 0);
}

/**
 * Flattens groups into the single list the keyboard walks, so "next" means the
 * same thing visually in every row.
 */
export interface FlatRow {
  result: SearchResult;
  groupIndex: number;
  itemIndex: number;
}

export function flattenGroups(groups: readonly ResultGroup[]): FlatRow[] {
  const rows: FlatRow[] = [];
  groups.forEach((group, groupIndex) => {
    group.items.forEach((result, itemIndex) => {
      rows.push({ result, groupIndex, itemIndex });
    });
  });
  return rows;
}

export function findRowIndex(rows: readonly FlatRow[], resultId: string | null): number {
  if (!resultId) return -1;
  return rows.findIndex((row) => row.result.id === resultId);
}

export type RowMove = 'next' | 'previous' | 'row-next' | 'row-previous';

/** Resulting cursor position, clamped into range. `columns` is the visible row width. */
export function moveCursor(current: number, total: number, move: RowMove, columns: number): number {
  if (total <= 0) return -1;
  // Nothing selected yet: any move lands on the first result.
  if (current < 0) return 0;
  const at = current;
  const cols = Math.max(1, columns);
  switch (move) {
    case 'next':
      return Math.min(total - 1, at + 1);
    case 'previous':
      return Math.max(0, at - 1);
    case 'row-next':
      return Math.min(total - 1, at + cols);
    case 'row-previous':
      return Math.max(0, at - cols);
  }
}

/** Largest number of cards visible in one row at the current panel width. */
export function columnsForWidth(panelWidth: number, cardWidth: number, gap: number): number {
  if (cardWidth <= 0) return 1;
  return Math.max(1, Math.floor((panelWidth + gap) / (cardWidth + gap)));
}