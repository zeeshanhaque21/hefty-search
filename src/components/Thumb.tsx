import { useEffect, useState } from 'react';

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
  const [failed, setFailed] = useState(false);
  const [loaded, setLoaded] = useState(false);
  const Glyph = KIND_GLYPH[kind];

  useEffect(() => {
    setFailed(false);
    setLoaded(false);
  }, [url]);

  return (
    <span className="thumb" style={{ borderRadius: rounded }}>
      {url && !failed ? (
        <img
          className={`thumb-img${loaded ? ' is-loaded' : ''}`}
          src={url}
          alt={alt}
          loading="lazy"
          decoding="async"
          onLoad={() => setLoaded(true)}
          onError={() => setFailed(true)}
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