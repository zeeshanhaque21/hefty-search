import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { MediaPlayer } from '../../src/components/MediaPlayer';

/**
 * jsdom ships a media element that never loads, never has a duration and never
 * seeks. These are the browser behaviours the player depends on, stubbed so the
 * component's own logic is what is under test. This is NOT evidence that
 * decoding, seeking or a protocol works; that needs a real browser.
 */
function stubMedia(node: HTMLElement, duration: number) {
  const seeks: number[] = [];
  let current = 0;
  Object.defineProperty(node, 'duration', { value: duration, configurable: true });
  Object.defineProperty(node, 'currentTime', {
    configurable: true,
    get: () => current,
    set: (value: number) => {
      seeks.push(value);
      current = value;
    },
  });
  Object.defineProperty(node, 'error', { value: null, configurable: true, writable: true });
  return seeks;
}

const VIDEO = {
  kind: 'video' as const,
  name: 'sunset-clip.mov',
  src: 'hefty-media://localhost/fixture7',
  posterSrc: undefined,
  seekKey: 'fixture7|hefty-media://localhost/fixture7',
  seekSeconds: 7.5,
};

describe('MediaPlayer seeks the utterance start', () => {
  it('seeks once to a finite offset and leaves a later ready event alone', () => {
    render(<MediaPlayer {...VIDEO} />);
    const video = screen.getByLabelText(/preview video/i);
    const seeks = stubMedia(video, 14);

    fireEvent.loadedMetadata(video);
    expect(seeks).toEqual([7.5]);

    // `canplay` and `timeupdate` both fire in a real browser after metadata.
    // Re-seeking on either would drag the playhead back to the hit and fight the
    // person using the native controls.
    fireEvent.canPlay(video);
    fireEvent.timeUpdate(video);
    expect(seeks).toEqual([7.5]);
  });

  it('treats an offset of zero as a real position, not as absent', () => {
    render(<MediaPlayer {...VIDEO} seekSeconds={0} />);
    const video = screen.getByLabelText(/preview video/i);
    const seeks = stubMedia(video, 8.761438);

    fireEvent.loadedMetadata(video);
    expect(seeks).toEqual([0]);
    expect(screen.getByText(/0:00/)).toBeVisible();
  });

  it('shows no caption and never seeks when the index carries no offset', () => {
    render(<MediaPlayer {...VIDEO} seekSeconds={undefined} />);
    const video = screen.getByLabelText(/preview video/i);
    const seeks = stubMedia(video, 14);

    fireEvent.loadedMetadata(video);
    expect(seeks).toEqual([]);
    expect(screen.queryByText(/frame at/i)).toBeNull();
  });

  it('names the position in mm:ss rather than a duration or a date', () => {
    render(<MediaPlayer {...VIDEO} seekSeconds={65} />);
    const video = screen.getByLabelText(/preview video/i);
    stubMedia(video, 300);
    fireEvent.loadedMetadata(video);
    expect(screen.getByText(/1:05/)).toBeVisible();
  });
});

describe('MediaPlayer refuses an offset it cannot honour', () => {
  const cases: Array<[string, number]> = [
    ['negative', -1],
    ['not a number', Number.NaN],
    ['infinite', Number.POSITIVE_INFINITY],
  ];

  it.each(cases)('warns and does not seek for a %s offset', (_label, offset) => {
    render(<MediaPlayer {...VIDEO} seekSeconds={offset} />);
    const video = screen.getByLabelText(/preview video/i);
    const seeks = stubMedia(video, 14);

    fireEvent.loadedMetadata(video);
    // Clamping quietly would move the playhead somewhere the hit never was and
    // still look like it worked, so the refusal has to be visible.
    expect(seeks).toEqual([]);
    expect(screen.getByRole('status')).toHaveTextContent(/could not be played|position/i);
  });

  it('warns when the offset is past the end of the loaded media', () => {
    render(<MediaPlayer {...VIDEO} seekSeconds={42} />);
    const video = screen.getByLabelText(/preview video/i);
    const seeks = stubMedia(video, 14);

    fireEvent.loadedMetadata(video);
    expect(seeks).toEqual([]);
    expect(screen.getByRole('status')).toHaveTextContent(/past the end|14s|0:14/);
  });

  it('waits for metadata rather than guessing the duration', () => {
    render(<MediaPlayer {...VIDEO} />);
    const video = screen.getByLabelText(/preview video/i);
    const seeks = stubMedia(video, Number.NaN);

    fireEvent.timeUpdate(video);
    expect(seeks).toEqual([]);
    // An unbounded duration cannot rule the offset out, so the seek waits instead
    // of being refused on incomplete information.
    fireEvent.loadedMetadata(video);
    expect(seeks).toEqual([7.5]);
  });
});

describe('MediaPlayer resets when the source changes', () => {
  it('never lets the old element move the new one', () => {
    const { rerender } = render(<MediaPlayer {...VIDEO} />);
    const first = screen.getByLabelText(/preview video/i);
    const firstSeeks = stubMedia(first, 14);
    fireEvent.loadedMetadata(first);
    expect(firstSeeks).toEqual([7.5]);

    rerender(
      <MediaPlayer
        {...VIDEO}
        src="hefty-media://localhost/fixture6"
        seekKey="fixture6|hefty-media://localhost/fixture6"
        seekSeconds={2}
      />,
    );

    const second = screen.getByLabelText(/preview video/i);
    expect(second).not.toBe(first);
    const secondSeeks = stubMedia(second, 14);
    fireEvent.loadedMetadata(second);
    expect(secondSeeks).toEqual([2]);

    // A late event from the source that has already been replaced must not be
    // able to seek, or repaint, the element now on screen.
    fireEvent.loadedMetadata(first);
    fireEvent.error(first);
    expect(secondSeeks).toEqual([2]);
    expect(screen.queryByRole('status')).toBeNull();
    expect(screen.queryByRole('alert')).toBeNull();
  });
});

describe('MediaPlayer starts and fails honestly', () => {
  it('never autoplays and asks the browser for metadata only', () => {
    const play = vi.spyOn(window.HTMLMediaElement.prototype, 'play');
    render(<MediaPlayer {...VIDEO} />);
    const video = screen.getByLabelText(/preview video/i);
    stubMedia(video, 14);

    expect(video).not.toHaveAttribute('autoplay');
    expect(video).toHaveAttribute('controls');
    expect(video.getAttribute('preload')).toBe('metadata');
    fireEvent.loadedMetadata(video);
    expect(play).not.toHaveBeenCalled();
  });

  it('reports a media error as unavailable instead of claiming the preview works', () => {
    render(<MediaPlayer {...VIDEO} />);
    const video = screen.getByLabelText(/preview video/i);
    stubMedia(video, 14);

    Object.defineProperty(video, 'error', {
      configurable: true,
      value: { code: 4, message: 'no supported source' },
    });
    fireEvent.error(video);

    const alert = screen.getByRole('alert');
    expect(alert).toHaveTextContent(/cannot play|could not be decoded|unavailable/i);
    expect(screen.queryByText(/preview ready/i)).toBeNull();
  });
});

describe('MediaPlayer source vetting', () => {
  it('never renders a media element for a refused source', () => {
    render(
      <MediaPlayer
        {...VIDEO}
        src={'javascript:alert(1)'}
        posterSrc={'data:text/html,<script>alert(1)</script>'}
      />,
    );
    expect(document.querySelector('video')).toBeNull();
    expect(document.querySelector('img')).toBeNull();
    expect(screen.getByText(/only metadata is shown/i)).toBeVisible();
  });

  it('accepts a sealed frame as the poster and gives the video a name', () => {
    render(<MediaPlayer {...VIDEO} posterSrc="data:image/jpeg;base64,/9j/4AAQ" />);
    const video = screen.getByLabelText(/sunset-clip\.mov/);
    expect(video.getAttribute('poster')).toBe('data:image/jpeg;base64,/9j/4AAQ');
  });

  it('gives an audio element its own label and no poster', () => {
    render(<MediaPlayer {...VIDEO} kind="audio" posterSrc={'data:image/jpeg;base64,/9j/4AAQ'} />);
    const audio = screen.getByLabelText(/preview audio/i);
    expect(audio.tagName).toBe('AUDIO');
    expect(audio).not.toHaveAttribute('poster');
  });
});