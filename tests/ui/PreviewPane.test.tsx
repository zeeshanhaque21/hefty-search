import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { PreviewPane } from '../../src/components/PreviewPane';
import type { PreviewPayload } from '../../src/lib/types';

/**
 * PreviewPane hands the payload to the player and keeps everything else it
 * already promised: metadata, extracted text and the reason a refused URL was
 * not played. jsdom cannot decode, so nothing here claims a real playback.
 */
function payload(overrides: Partial<PreviewPayload> = {}): PreviewPayload {
  return {
    id: 'fixture7',
    path: '/fixtures/Movies/Trips/sunset-clip.mov',
    name: 'sunset-clip.mov',
    kind: 'video',
    localUrl: 'hefty-media://localhost/fixture7',
    timestampSeconds: 7.5,
    ...overrides,
  };
}

function renderPane(preview: PreviewPayload | null) {
  return render(
    <PreviewPane preview={preview} loading={false} error={null} onClose={() => {}} />,
  );
}

describe('PreviewPane media wiring', () => {
  it('plays the vetted media URL and seeks the occurrence offset', () => {
    renderPane(payload());
    const video = screen.getByLabelText(/sunset-clip\.mov/);
    expect(video).toHaveAttribute('src', 'hefty-media://localhost/fixture7');
    expect(screen.getByText(/frame at 0:07/i)).toBeVisible();

    const seeks: number[] = [];
    let current = 0;
    Object.defineProperty(video, 'duration', { value: 14, configurable: true });
    Object.defineProperty(video, 'currentTime', {
      configurable: true,
      get: () => current,
      set: (value: number) => {
        seeks.push(value);
        current = value;
      },
    });
    fireEvent.loadedMetadata(video);
    expect(seeks).toEqual([7.5]);
  });

  it('uses the sealed frame as the poster and never a media URL as one', () => {
    const { unmount } = renderPane(
      payload({ thumbnailUrl: 'data:image/jpeg;base64,/9j/4AAQSkZJRg==' }),
    );
    expect(screen.getByLabelText(/sunset-clip\.mov/)).toHaveAttribute(
      'poster',
      'data:image/jpeg;base64,/9j/4AAQSkZJRg==',
    );
    unmount();

    renderPane(payload({ thumbnailUrl: 'hefty-media://localhost/fixture7' }));
    // The frame is vetted as an image in its own right, so the media protocol
    // cannot reach the poster even though it is the playable source.
    expect(screen.getByLabelText(/sunset-clip\.mov/)).not.toHaveAttribute('poster');
  });

  it('falls back to metadata and the reason when the source is refused', () => {
    renderPane(payload({ localUrl: 'https://example.com/clip.mp4', text: 'blue square', textKind: 'text' }));
    expect(document.querySelector('video')).toBeNull();
    expect(screen.getByText(/off this machine/i)).toBeVisible();
    // The fallback keeps the payload's own information.
    expect(screen.getByText('blue square')).toBeVisible();
    expect(screen.getByText('Video')).toBeVisible();
  });

  it('keeps extracted text visible when the media itself fails', () => {
    renderPane(payload({ text: 'Invoice Arctic four eight two one.', textKind: 'partial' }));
    const video = screen.getByLabelText(/sunset-clip\.mov/);
    Object.defineProperty(video, 'error', { configurable: true, value: { code: 4 } });
    fireEvent.error(video);

    expect(screen.getByRole('alert')).toHaveTextContent(/cannot play this media format/i);
    expect(screen.getByText(/Invoice Arctic four eight two one\./)).toBeVisible();
    expect(screen.getByText('Extracted text (partial)')).toBeVisible();
  });

  it('gives audio an element with no poster and names a zero offset', () => {
    renderPane(
      payload({
        id: 'fixture8',
        name: 'voice-memo-bridge.m4a',
        kind: 'audio',
        localUrl: 'hefty-media://localhost/fixture8',
        timestampSeconds: 0,
        thumbnailUrl: 'data:image/jpeg;base64,/9j/4AAQSkZJRg==',
      }),
    );
    const audio = screen.getByLabelText(/voice-memo-bridge\.m4a/);
    expect(audio.tagName).toBe('AUDIO');
    expect(audio).not.toHaveAttribute('poster');
    expect(screen.getByText(/starts at 0:00/i)).toBeVisible();
  });

  it('still shows a photo inline without a player', () => {
    renderPane(
      payload({
        id: 'fixture0',
        name: 'harbour-bridge-at-dusk.jpg',
        kind: 'photo',
        localUrl: 'data:image/jpeg;base64,/9j/4AAQSkZJRg==',
      }),
    );
    expect(document.querySelector('video')).toBeNull();
    expect(document.querySelector('audio')).toBeNull();
    expect(screen.getByAltText('harbour-bridge-at-dusk.jpg')).toBeVisible();
  });
});