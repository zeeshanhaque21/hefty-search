import { useState } from 'react';

import type { FileKind } from '../lib/types';
import { AudioIcon, PhotoIcon, TextIcon, VideoIcon } from './Icons';

const KIND_GLYPH: Record<FileKind, typeof PhotoIcon> = {
  photo: PhotoIcon,
  video: VideoIcon,
  audio: AudioIcon,
  document: TextIcon,
};

interface ThumbProps {
  kind: FileKind;
  url?: string;
  alt: string;
  rounded?: number;
}

/**
 * Thumbnail with an honest fallback. When the backend has no thumbnail URL, or
 * the URL fails, the card shows the kind glyph instead of a broken image.
 */
export function Thumb({ kind, url, alt, rounded = 10 }: ThumbProps) {
  const [state, setState] = useState({ url, failed: false, loaded: false });
  // Adjusting state during render when the source changes is the documented
  // pattern and avoids a flash of the previous thumbnail.
  if (state.url !== url) setState({ url, failed: false, loaded: false });
  const { failed, loaded } = state;
  const Glyph = KIND_GLYPH[kind];

  return (
    <span className="thumb" style={{ borderRadius: rounded }}>
      {url && !failed ? (
        <img
          className={`thumb-img${loaded ? ' is-loaded' : ''}`}
          src={url}
          alt={alt}
          loading="lazy"
          decoding="async"
          onLoad={() => setState({ url, failed: false, loaded: true })}
          onError={() => setState({ url, failed: true, loaded: false })}
        />
      ) : null}
      {(!url || failed || !loaded) && (
        <span className="thumb-fallback" aria-hidden={!failed && !url}>
          <Glyph size={22} />
        </span>
      )}
    </span>
  );
}