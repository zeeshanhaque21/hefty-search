import { describe, expect, it } from 'vitest';

import {
  basename,
  formatBytes,
  formatCount,
  formatDateTime,
  formatDimensions,
  formatDuration,
  formatElapsed,
  formatPercent,
  formatRate,
  formatTimestamp,
  shortenName,
} from '../../src/lib/format';

describe('formatBytes', () => {
  it('scales units and keeps small values exact', () => {
    expect(formatBytes(0)).toBe('0 B');
    expect(formatBytes(999)).toBe('999 B');
    expect(formatBytes(1024)).toBe('1.0 KB');
    expect(formatBytes(1536)).toBe('1.5 KB');
    expect(formatBytes(5_242_880)).toBe('5.0 MB');
    expect(formatBytes(1_073_741_824)).toBe('1.0 GB');
  });

  it('says unknown rather than guessing', () => {
    expect(formatBytes(undefined)).toBe('unknown size');
    expect(formatBytes(-1)).toBe('unknown size');
  });
});

describe('formatTimestamp', () => {
  it('formats media offsets the way a player would', () => {
    expect(formatTimestamp(7)).toBe('7s');
    expect(formatTimestamp(65)).toBe('1:05');
    expect(formatTimestamp(3725)).toBe('1:02:05');
    expect(formatTimestamp(0)).toBe('0s');
  });

  it('returns nothing when there is no offset', () => {
    expect(formatTimestamp(undefined)).toBe('');
    expect(formatTimestamp(-2)).toBe('');
    expect(formatDuration(Number.NaN)).toBe('');
  });
});

describe('indexing numbers', () => {
  it('formats elapsed time and rate', () => {
    expect(formatElapsed(75)).toBe('1m 15s');
    expect(formatElapsed(0)).toBe('0m 00s');
    expect(formatRate(0)).toBe('-');
    expect(formatRate(0.42)).toBe('0.42 files/s');
    expect(formatRate(2.35)).toBe('2.4 files/s');
    expect(formatRate(42.6)).toBe('43 files/s');
  });

  it('formats counts and percentages', () => {
    expect(formatCount(1234)).toMatch(/1.234|1,234/);
    expect(formatPercent(0)).toBe('0%');
    expect(formatPercent(0.126)).toBe('13%');
    expect(formatPercent(4)).toBe('100%');
    expect(formatPercent(Number.NaN)).toBe('0%');
  });

  it('reports missing dimensions as nothing to show', () => {
    expect(formatDimensions(1920, 1080)).toBe('1,920 x 1,080');
    expect(formatDimensions(undefined, 1080)).toBe('');
  });
});

describe('names', () => {
  it('middle truncates and keeps the extension', () => {
    expect(shortenName('short.jpg')).toBe('short.jpg');
    const long = shortenName('a-really-long-screenshot-name-from-2026.png', 20);
    expect(long.length).toBeLessThanOrEqual(20);
    expect(long.endsWith('.png')).toBe(true);
    expect(long).toContain('…');
  });

  it('handles names without an extension', () => {
    expect(shortenName('a'.repeat(40), 10)).toContain('…');
  });

  it('reads a basename from either separator', () => {
    expect(basename('/Users/me/Pictures/a.jpg')).toBe('a.jpg');
    expect(basename('C:\\Users\\me\\a.jpg')).toBe('a.jpg');
  });
});

describe('formatDateTime', () => {
  it('degrades to unknown for junk', () => {
    expect(formatDateTime(undefined)).toBe('unknown');
    expect(formatDateTime('not-a-date')).toBe('unknown');
    expect(formatDateTime('2026-02-02T10:00:00Z')).not.toBe('unknown');
  });
});