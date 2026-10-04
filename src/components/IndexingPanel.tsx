import type { FolderSummary, IndexingState, ModelStatus } from '../lib/types';
import { formatCount, formatDateTime, formatElapsed, formatPercent, formatRate } from '../lib/format';
import { AlertIcon, CloseIcon, DownloadIcon, FolderPlusIcon, PauseIcon, PlayIcon } from './Icons';

interface IndexingPanelProps {
  indexing: IndexingState;
  models: ModelStatus;
  folders: readonly FolderSummary[];
  errors: readonly string[];
  onChooseFolders(): void;
  onRemoveFolder(folderId: string): void;
  onPause(): void;
  onResume(): void;
  onPrepareModels(): void;
  onClose(): void;
}

const STATUS_COPY: Record<IndexingState['status'], string> = {
  idle: 'Nothing running',
  running: 'Indexing',
  paused: 'Paused',
  completed: 'Index complete',
  error: 'Indexing failed',
};

function ProgressBar({ value, label }: { value: number; label: string }) {
  const pct = Math.min(100, Math.max(0, Math.round(value * 100)));
  return (
    <div
      className="progress"
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={pct}
    >
      <span className="progress-fill" style={{ width: `${pct}%` }} />
    </div>
  );
}

export function IndexingPanel({
  indexing,
  models,
  folders,
  errors,
  onChooseFolders,
  onRemoveFolder,
  onPause,
  onResume,
  onPrepareModels,
  onClose,
}: IndexingPanelProps) {
  const running = indexing.status === 'running';
  const percent = indexing.total > 0 ? indexing.processed / indexing.total : 0;

  return (
    <section className="sheet" aria-label="Indexing">
      <header className="sheet-head">
        <h2>Indexing</h2>
        <button type="button" className="icon-button" aria-label="Close indexing panel" onClick={onClose}>
          <CloseIcon size={16} />
        </button>
      </header>

      <div className="sheet-body">
        <div className="stat-row">
          <div className="stat">
            <span className="stat-value">{STATUS_COPY[indexing.status]}</span>
            <span className="stat-label">Status</span>
          </div>
          <div className="stat">
            <span className="stat-value">
              {formatCount(indexing.processed)} / {formatCount(indexing.total)}
            </span>
            <span className="stat-label">Files</span>
          </div>
          <div className="stat">
            <span className="stat-value">{formatElapsed(indexing.elapsedSeconds)}</span>
            <span className="stat-label">Elapsed</span>
          </div>
          <div className="stat">
            <span className="stat-value">{formatRate(indexing.filesPerSecond)}</span>
            <span className="stat-label">Rate</span>
          </div>
        </div>

        <ProgressBar value={percent} label="Indexing progress" />

        {indexing.currentFile ? (
          <p className="current-file" title={indexing.currentFile}>
            {indexing.currentFile}
          </p>
        ) : null}

        <div className="button-row">
          {running ? (
            <button type="button" className="button" onClick={onPause}>
              <PauseIcon size={15} /> Pause
            </button>
          ) : (
            <button
              type="button"
              className="button"
              onClick={onResume}
              disabled={indexing.status === 'completed' && indexing.total === 0}
            >
              <PlayIcon size={15} /> Resume
            </button>
          )}
          <button type="button" className="button" onClick={onChooseFolders}>
            <FolderPlusIcon size={15} /> Add folders
          </button>
        </div>

        <section className="sheet-section" aria-label="Models">
          <h3>Models</h3>
          <p className={models.ready ? 'ok' : 'warn'}>
            {models.ready
              ? 'Ready. Semantic and text search are both available.'
              : models.message || 'Not ready. Semantic search is unavailable until models are prepared.'}
          </p>
          {models.downloading || models.progress > 0 ? (
            <>
              <ProgressBar value={models.progress} label="Model preparation progress" />
              <p className="stat-label">{formatPercent(models.progress)}</p>
            </>
          ) : null}
          <button type="button" className="button" onClick={onPrepareModels} disabled={models.downloading}>
            <DownloadIcon size={15} /> {models.ready ? 'Verify downloads' : 'Prepare models'}
          </button>
        </section>

        <section className="sheet-section" aria-label="Folders">
          <h3>Folders</h3>
          {folders.length === 0 ? (
            <p className="muted">No folders indexed yet.</p>
          ) : (
            <ul className="folder-list">
              {folders.map((folder) => (
                <li key={folder.id}>
                  <span className="folder-path" title={folder.path}>
                    {folder.path}
                  </span>
                  <span className="folder-meta">
                    {folder.status} · {formatCount(folder.fileCount)}
                  </span>
                  <button
                    type="button"
                    className="link-button is-danger"
                    onClick={() => onRemoveFolder(folder.id)}
                  >
                    Remove
                  </button>
                </li>
              ))}
            </ul>
          )}
          <p className="muted">Removing a folder only deletes its index records. Originals are untouched.</p>
        </section>

        {errors.length > 0 ? (
          <section className="sheet-section" aria-label="Errors">
            <h3>
              <AlertIcon size={14} /> Needs attention
            </h3>
            <ul className="error-list">
              {[...errors, ...indexing.errors].map((error, position) => (
                <li key={`${error}-${position}`}>{error}</li>
              ))}
            </ul>
          </section>
        ) : null}

        <p className="muted">State read {formatDateTime(new Date().toISOString())}</p>
      </div>
    </section>
  );
}