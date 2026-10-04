import { useRef, useState } from 'react';

import { rejectionMessage, vetPreviewImageUrl, vetPreviewUrl } from '../lib/previewUrl';

/**
 * One `<audio>`/`<video>` for an already-chosen, already-vetted source.
 *
 * The component owns exactly three behaviours the panel cannot get any other way:
 *
 * 1. It vets the source itself. Nothing here trusts `src`; a refused URL renders
 *    no media element at all, which is stronger than rendering one that fails.
 * 2. It seeks the hit's own offset exactly once, when metadata arrives. The
 *    offset is the UTTERANCE start, never a mid-word guess, and it is applied
 *    once per source: a `canplay` or `timeupdate` afterwards would drag the
 *    playhead back and fight the person using the native controls.
 * 3. It says so when it cannot do that. A negative, non-finite or past-the-end
 *    offset is reported, not clamped, because a clamp silently plays the wrong
 *    moment while looking like it worked.
 */

export type MediaKind = 'audio' | 'video';

interface MediaPlayerProps {
  kind: MediaKind;
  /** File name, used for the element's accessible name. */
  name: string;
  /** Candidate source. Vetted here, not by the caller. */
  src: string | undefined;
  /** Candidate sealed frame. Vetted as an image here, independently of `src`. */
  posterSrc?: string | undefined;
  /**
   * Identity of the source being played. Changing it re-arms the one seek, so a
   * new preview seeks for itself instead of inheriting the previous one's state.
   */
  seekKey: string;
  /** Offset of the hit inside the media, when the index recorded one. */
  seekSeconds?: number | undefined;
}

/** `m:ss`, the readable position form. Never a duration, never a date. */
function clock(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds));
  const minutes = Math.floor(whole / 60);
  const rest = whole % 60;
  return `${minutes}:${String(rest).padStart(2, '0')}`;
}

export function MediaPlayer({ kind, name, src, posterSrc, seekKey, seekSeconds }: MediaPlayerProps) {
  const elementRef = useRef<HTMLVideoElement | null>(null);
  // Which source the one allowed seek has already been spent on. A ref, so the
  // loadedmetadata handler sees the current value without re-subscribing. It
  // carries its own key rather than being cleared when the key changes: an entry
  // for a source that is gone can simply never match again, so a new source needs
  // no reset and a late event from the old one cannot spend the new one's seek.
  const seekSpentFor = useRef<{ key: string } | null>(null);
  const [state, setState] = useState<{ key: string; note: string | null; error: string | null }>({
    key: seekKey,
    note: null,
    error: null,
  });
  // Adjusting state during render when the source changes is the documented
  // pattern, and it is how the Thumb component already does it. The alternative,
  // an effect that cleared this state, caused a cascading render per swap.
  if (state.key !== seekKey) setState({ key: seekKey, note: null, error: null });
  const { note: seekNote, error: mediaError } = state;

  const verdict = vetPreviewUrl(src);
  const poster = kind === 'video' ? vetPreviewImageUrl(posterSrc) : { ok: false as const, reason: 'empty' as const };
  const caption = kind === 'video' ? 'Frame at' : 'Starts at';

  if (!verdict.ok) {
    return <p className="media-note">{rejectionMessage(verdict.reason)}</p>;
  }

  /**
   * Seek once per source, and only into a range the loaded media can actually
   * reach. Called from `loadedmetadata`, never from `timeupdate`.
   */
  const applySeek = () => {
    const node = elementRef.current;
    if (!node || seekSpentFor.current?.key === seekKey) return;
    if (seekSeconds === undefined) return;

    if (!Number.isFinite(seekSeconds) || seekSeconds < 0) {
      setState((current) => ({
        ...current,
        note: 'The recorded position is not a usable time, so the media starts where it starts.',
      }));
      return;
    }

    const duration = node.duration;
    // An unbounded duration cannot rule the offset out yet, so the seek waits
    // rather than being refused on incomplete information.
    if (Number.isFinite(duration) && seekSeconds > duration) {
      setState((current) => ({
        ...current,
        note: `The recorded position ${clock(seekSeconds)} is past the end of this ${clock(duration)} media, so it was not used.`,
      }));
      return;
    }

    seekSpentFor.current = { key: seekKey };
    node.currentTime = seekSeconds;
  };

  const reportError = () => {
    const code = elementRef.current?.error?.code;
    const reason =
      code === 4
        ? 'This system cannot play this media format.'
        : code === 3
          ? 'The media could not be decoded.'
          : code === 2
            ? 'The media file could not be read.'
            : 'The media is unavailable.';
    // Never a green "preview ready": the metadata and OCR text below this stays
    // on screen, but the media itself is reported as failed.
    setState((current) => ({
      ...current,
      error: `${reason} Only its metadata and text are shown.`,
    }));
  };

  const shared = {
    className: kind === 'video' ? 'preview-video media-element' : 'preview-audio media-element',
    src: verdict.url,
    controls: true,
    // Metadata only: nothing is fetched until the person presses play.
    preload: 'metadata' as const,
    'aria-label': `${kind === 'video' ? 'Preview video' : 'Preview audio'}: ${name}`,
    onLoadedMetadata: applySeek,
    onError: reportError,
  };

  return (
    <div className="media-player" data-media-kind={kind}>
      {kind === 'video' ? (
        <video
          {...shared}
          key={seekKey}
          ref={elementRef}
          poster={poster.ok ? poster.url : undefined}
          playsInline
        />
      ) : (
        <audio {...shared} key={seekKey} ref={elementRef as React.Ref<HTMLAudioElement>} />
      )}

      {seekSeconds !== undefined ? (
        <p className="media-caption">
          {caption} {clock(seekSeconds)}
        </p>
      ) : null}

      {seekNote ? (
        <p className="media-note" role="status">
          {seekNote}
        </p>
      ) : null}

      {mediaError ? (
        <p className="media-note is-error" role="alert">
          {mediaError}
        </p>
      ) : null}
    </div>
  );
}