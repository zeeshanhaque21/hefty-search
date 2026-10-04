import type { PreviewPayload } from '../lib/types';
import {
  formatBytes,
  formatDateTime,
  formatDimensions,
  formatDuration,
  shortenName,
} from '../lib/format';
import { KIND_SINGULAR } from '../lib/query';
import { rejectionMessage, vetPreviewUrl } from '../lib/previewUrl';
import { AlertIcon, CloseIcon, KeyboardIcon } from './Icons';
import { MediaPlayer } from './MediaPlayer';
import { Thumb } from './Thumb';

interface PreviewPaneProps {
  preview: PreviewPayload | null;
  loading: boolean;
  error: string | null;
  onClose(): void;
  onNext?(): void;
  onPrevious?(): void;
  position?: string;
}

function MetaRow({ label, value }: { label: string; value: string }) {
  if (!value) return null;
  return (
    <div className="meta-row">
      <dt>{label}</dt>
      <dd title={value}>{value}</dd>
    </div>
  );
}

export function PreviewPane({ preview, loading, error, onClose, onNext, onPrevious, position }: PreviewPaneProps) {
  const body = () => {
    if (loading) {
      return (
        <div className="preview-body state-block">
          <span className="spinner" />
          <p className="state-sub">Loading preview</p>
        </div>
      );
    }

    if (error) {
      return (
        <div className="preview-body state-block" role="alert">
          <AlertIcon size={26} />
          <p className="state-title">Preview unavailable</p>
          <p className="state-sub">{error}</p>
        </div>
      );
    }

    if (!preview) return null;

    // F8: the URL is vetted before it reaches a media element. A rejected URL
    // falls back to metadata plus a reason, never to an unvetted src. The player
    // vets its own source again on the way in; the verdict here decides only
    // whether there is anything to hand it.
    const verdict = vetPreviewUrl(preview.localUrl);
    const mediaUrl = verdict.ok ? verdict.url : null;

    const media = mediaUrl ? (
      preview.kind === 'photo' ? (
        <img className="preview-image" src={mediaUrl} alt={preview.name} />
      ) : preview.kind === 'video' || preview.kind === 'audio' ? (
        <MediaPlayer
          kind={preview.kind}
          name={preview.name}
          src={mediaUrl}
          posterSrc={preview.thumbnailUrl}
          // The occurrence offset is the utterance start, and the key is what
          // makes it a one-time seek per source instead of per render.
          seekKey={`${preview.id}|${mediaUrl}`}
          seekSeconds={preview.timestampSeconds}
        />
      ) : null
    ) : null;

    return (
      <div className="preview-body">
        {media ??
          (preview.kind === 'audio' || preview.kind === 'video' ? (
            <div className="preview-thumb-wrap">
              <Thumb kind={preview.kind} url={mediaUrl ?? undefined} alt={preview.name} rounded={14} />
            </div>
          ) : null)}

        {verdict.ok ? null : (
          <p className="preview-note">{rejectionMessage(verdict.reason)}</p>
        )}

        {preview.text && preview.textKind !== 'none' ? (
          <div className="preview-text">
            <p className="preview-text-label">
              {preview.textKind === 'partial' ? 'Extracted text (partial)' : 'Extracted text'}
            </p>
            <pre>{preview.text}</pre>
          </div>
        ) : null}

        <dl className="meta">
          <MetaRow label="Kind" value={KIND_SINGULAR[preview.kind]} />
          <MetaRow label="Path" value={preview.path} />
          <MetaRow label="Size" value={formatBytes(preview.sizeBytes)} />
          <MetaRow label="Modified" value={formatDateTime(preview.modifiedAt)} />
          <MetaRow label="Created" value={preview.createdAt ? formatDateTime(preview.createdAt) : ''} />
          <MetaRow label="Dimensions" value={formatDimensions(preview.width, preview.height)} />
          <MetaRow label="Length" value={formatDuration(preview.durationSeconds)} />
          <MetaRow label="Pages" value={preview.pageCount ? String(preview.pageCount) : ''} />
          {preview.mimeType ? <MetaRow label="Type" value={preview.mimeType} /> : null}
          {preview.truncated ? <MetaRow label="Note" value="Preview content was truncated" /> : null}
          {preview.details?.map((detail) => (
            <MetaRow key={detail.label} label={detail.label} value={detail.value} />
          ))}
        </dl>
      </div>
    );
  };

  return (
    <aside className="preview" aria-label="Preview">
      <header className="preview-head">
        <p className="preview-title" title={preview?.name ?? ''}>
          {preview ? shortenName(preview.name, 34) : 'Preview'}
        </p>
        <div className="preview-nav">
          {position ? <span className="preview-position">{position}</span> : null}
          {onPrevious ? (
            <button type="button" className="icon-button" aria-label="Previous result" onClick={onPrevious}>
              ↑
            </button>
          ) : null}
          {onNext ? (
            <button type="button" className="icon-button" aria-label="Next result" onClick={onNext}>
              ↓
            </button>
          ) : null}
          <button type="button" className="icon-button" aria-label="Close preview" onClick={onClose}>
            <CloseIcon size={16} />
          </button>
        </div>
      </header>
      {body()}
      <footer className="preview-foot">
        <KeyboardIcon size={14} />
        <span>Esc closes · ↑↓ steps</span>
      </footer>
    </aside>
  );
}