/**
 * SYNTHETIC TEST DATA. Not a library, not a demo corpus, not runtime content.
 *
 * Used only by the fixture backend so `pnpm dev` in a plain browser and the
 * vitest/component tests have something to render without a native runtime.
 * Every string here is invented. `fixtures.ts` is never imported by the Tauri
 * path, and the panel labels fixture results as synthetic.
 */

import type { FileKind, SearchResult } from './types';

const PALETTE: Record<FileKind, [string, string]> = {
  photo: ['#2b4c7e', '#6ea8d8'],
  video: ['#123f3a', '#5fc0a8'],
  audio: ['#4a2b6b', '#b183d6'],
  document: ['#6b3a2b', '#e0a273'],
};

const GLYPH: Record<FileKind, string> = {
  photo: '<rect x="6" y="8" width="20" height="16" rx="2"/><circle cx="12" cy="14" r="2.5"/>',
  video: '<path d="M8 8l16 8-16 8z"/>',
  audio: '<path d="M10 24V10l12-2v12"/><circle cx="8" cy="24" r="2.6"/><circle cx="20" cy="20" r="2.6"/>',
  document: '<path d="M9 6h9l5 5v17H9z"/><path d="M18 6v5h5"/>',
};

/** Inline SVG so the preview never touches the network. */
export function fixtureThumbnail(kind: FileKind, seed: string): string {
  const [from, to] = PALETTE[kind];
  const svg = [
    `<svg xmlns="http://www.w3.org/2000/svg" width="320" height="320" viewBox="0 0 32 32">`,
    `<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1">`,
    `<stop offset="0" stop-color="${from}"/><stop offset="1" stop-color="${to}"/>`,
    `</linearGradient></defs>`,
    `<rect width="32" height="32" fill="url(#g)"/>`,
    `<g fill="none" stroke="rgba(255,255,255,0.72)" stroke-width="1.4" stroke-linejoin="round">${GLYPH[kind]}</g>`,
    `<text x="4" y="30" font-family="monospace" font-size="3.4" fill="rgba(255,255,255,0.6)">${seed}</text>`,
    `</svg>`,
  ].join('');
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
}

interface Seed {
  name: string;
  kind: FileKind;
  words: string[];
  snippet: string;
  score: number;
  matchType: SearchResult['matchType'];
  seconds?: number;
}

const SEEDS: Seed[] = [
  {
    name: 'harbour-bridge-at-dusk.jpg',
    kind: 'photo',
    words: ['bridge', 'harbour', 'dusk', 'span', 'water'],
    snippet: 'Steel arch bridge over water at dusk.',
    score: 0.94,
    matchType: 'semantic',
  },
  {
    name: 'boardwalk-path.png',
    kind: 'photo',
    words: ['boardwalk', 'path', 'palm', 'trail'],
    snippet: 'Narrow boardwalk between palms.',
    score: 0.81,
    matchType: 'semantic',
  },
  {
    name: 'foggy-jetty.webp',
    kind: 'photo',
    words: ['jetty', 'fog', 'harbour', 'water'],
    snippet: 'Fog over a wooden jetty.',
    score: 0.77,
    matchType: 'semantic',
  },
  {
    name: 'sunset-lake.png',
    kind: 'photo',
    words: ['sunset', 'lake', 'water', 'dusk'],
    snippet: 'Low sun over a calm lake.',
    score: 0.63,
    matchType: 'lexical',
  },
  {
    name: 'invoice-2024-03.pdf',
    kind: 'document',
    words: ['invoice', 'total', 'amount', 'due', 'vendor'],
    snippet: 'Total due 1,240.00. Payment terms net 30.',
    score: 0.9,
    matchType: 'ocr',
  },
  {
    name: 'lease-agreement.docx',
    kind: 'document',
    words: ['lease', 'agreement', 'rent', 'tenant'],
    snippet: 'Covers the waterfront unit on Pier 4.',
    score: 0.72,
    matchType: 'ocr',
  },
  {
    name: 'harbour-tour.mp4',
    kind: 'video',
    words: ['harbour', 'bridge', 'tour', 'aerial'],
    snippet: 'Aerial pass over the harbour.',
    score: 0.88,
    matchType: 'semantic',
    seconds: 42,
  },
  {
    name: 'sunset-clip.mov',
    kind: 'video',
    words: ['sunset', 'water', 'clip'],
    snippet: 'Handheld clip of the water at sunset.',
    score: 0.69,
    matchType: 'semantic',
    seconds: 7.5,
  },
  {
    name: 'voice-memo-bridge.m4a',
    kind: 'audio',
    words: ['bridge', 'reminder', 'voice', 'memo'],
    snippet: 'Spoken note mentioning the bridge inspection.',
    score: 0.8,
    matchType: 'semantic',
  },
  {
    name: 'podcast-episode-12.mp3',
    kind: 'audio',
    words: ['podcast', 'episode', 'interview'],
    snippet: 'Episode 12, harbour redevelopment interview.',
    score: 0.58,
    matchType: 'lexical',
  },
  {
    name: 'screenshot-error.png',
    kind: 'photo',
    words: ['screenshot', 'error', 'dialog'],
    snippet: 'Screenshot of a permission dialog.',
    score: 0.66,
    matchType: 'ocr',
  },
  {
    name: 'site-plan.pdf',
    kind: 'document',
    words: ['plan', 'site', 'pier', 'layout'],
    snippet: 'Site plan showing the pier layout.',
    score: 0.55,
    matchType: 'ocr',
  },
];

const MODIFIED = [
  '2026-09-28T10:00:00Z',
  '2026-06-14T10:00:00Z',
  '2026-02-02T10:00:00Z',
  '2025-11-20T10:00:00Z',
];

export const FIXTURE_FOLDER_ID = 'fixture-folder';

export const FIXTURE_RESULTS: SearchResult[] = SEEDS.map((seed, index) => {
  const directory = index % 3 === 0 ? 'Pictures/Harbour' : index % 3 === 1 ? 'Documents/Inbox' : 'Movies/Trips';
  const path = `/fixtures/${directory}/${seed.name}`;
  const result: SearchResult = {
    id: `fixture-${index}`,
    path,
    name: seed.name,
    kind: seed.kind,
    score: seed.score,
    matchType: seed.matchType,
    snippet: seed.snippet,
    thumbnailUrl: fixtureThumbnail(seed.kind, seed.name.slice(0, 10)),
    folderId: FIXTURE_FOLDER_ID,
    modifiedAt: MODIFIED[index % MODIFIED.length] ?? MODIFIED[0]!,
    sizeBytes: 240_000 + index * 91_337,
  };
  if (seed.seconds !== undefined) result.timestampSeconds = seed.seconds;
  return result;
});

export function fixtureWords(result: SearchResult): string[] {
  const seed = SEEDS.find((entry) => entry.name === result.name);
  return seed ? seed.words : [result.name];
}