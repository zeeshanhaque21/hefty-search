import type { FileKind, ModelStatus, Settings, ThemeMode } from '../lib/types';
import { FILE_KINDS } from '../lib/types';
import { KIND_LABELS } from '../lib/query';
import { AlertIcon, CloseIcon } from './Icons';

interface SettingsPanelProps {
  settings: Settings;
  models: ModelStatus;
  peopleSearchAvailable: boolean;
  onChange(patch: Partial<Settings>): void;
  onClose(): void;
  onPrepareModels(): void;
}

function Switch({
  id,
  checked,
  disabled,
  onChange,
  label,
  hint,
}: {
  id: string;
  checked: boolean;
  disabled?: boolean;
  onChange(value: boolean): void;
  label: string;
  hint?: string;
}) {
  return (
    <div className="setting-row">
      <label className="setting-label" htmlFor={id}>
        {label}
      </label>
      <input
        id={id}
        type="checkbox"
        role="switch"
        className="switch"
        checked={checked}
        disabled={disabled}
        onChange={(event) => onChange(event.currentTarget.checked)}
      />
      {hint ? <p className="setting-hint">{hint}</p> : null}
    </div>
  );
}

export function SettingsPanel({
  settings,
  models,
  peopleSearchAvailable,
  onChange,
  onClose,
  onPrepareModels,
}: SettingsPanelProps) {
  return (
    <section className="sheet" aria-label="Settings">
      <header className="sheet-head">
        <h2>Settings</h2>
        <button type="button" className="icon-button" aria-label="Close settings" onClick={onClose}>
          <CloseIcon size={16} />
        </button>
      </header>

      <div className="sheet-body">
        <section className="sheet-section">
          <h3>Appearance</h3>
          <div className="setting-row">
            <span className="setting-label">Theme</span>
            <div className="segmented" role="group" aria-label="Theme">
              {(['light', 'dark', 'system'] as ThemeMode[]).map((mode) => (
                <button
                  key={mode}
                  type="button"
                  className={`segment${settings.theme === mode ? ' is-on' : ''}`}
                  aria-pressed={settings.theme === mode}
                  onClick={() => onChange({ theme: mode })}
                >
                  {mode[0]?.toUpperCase()}
                  {mode.slice(1)}
                </button>
              ))}
            </div>
          </div>
          <Switch
            id="setting-motion"
            checked={!settings.reducedMotion}
            onChange={(value) => onChange({ reducedMotion: !value })}
            label="Animation"
            hint="Off follows the system reduce-motion preference and removes transitions."
          />
        </section>

        <section className="sheet-section">
          <h3>Indexing</h3>
          <div className="setting-row">
            <span className="setting-label">Mode</span>
            <div className="segmented" role="group" aria-label="Indexing mode">
              {(['watch', 'manual'] as const).map((mode) => (
                <button
                  key={mode}
                  type="button"
                  className={`segment${settings.indexingMode === mode ? ' is-on' : ''}`}
                  aria-pressed={settings.indexingMode === mode}
                  onClick={() => onChange({ indexingMode: mode })}
                >
                  {mode === 'watch' ? 'Watch folders' : 'Manual'}
                </button>
              ))}
            </div>
          </div>
          <Switch
            id="setting-backpack"
            checked={settings.backpackEnabled}
            onChange={(value) => onChange({ backpackEnabled: value })}
            label="Backpack shelf"
            hint="Shows the shelf under the results."
          />
        </section>

        <section className="sheet-section">
          <h3>Results</h3>
          <div className="setting-row">
            <label className="setting-label" htmlFor="setting-limit">
              Results per kind
            </label>
            <input
              id="setting-limit"
              className="number-input"
              type="number"
              min={4}
              max={200}
              step={4}
              value={settings.resultsPerGroup}
              onChange={(event) => {
                const value = Number(event.currentTarget.value);
                if (Number.isFinite(value)) onChange({ resultsPerGroup: Math.min(200, Math.max(4, value)) });
              }}
            />
          </div>
          <p className="setting-hint">
            Kinds in search: {FILE_KINDS.map((kind: FileKind) => KIND_LABELS[kind]).join(', ')}. Type{' '}
            <code>type:photo</code> and press Tab to narrow to one.
          </p>
        </section>

        <section className="sheet-section">
          <h3>Models</h3>
          <p className={models.ready ? 'ok' : 'warn'}>
            {models.ready ? 'Prepared and verified.' : models.message || 'Not prepared.'}
          </p>
          <button type="button" className="button" onClick={onPrepareModels} disabled={models.downloading}>
            {models.ready ? 'Verify downloads' : 'Prepare models'}
          </button>
        </section>

        <section className="sheet-section">
          <h3>People</h3>
          <Switch
            id="setting-people"
            checked={settings.peopleEnabled}
            disabled={!peopleSearchAvailable}
            onChange={(value) => onChange({ peopleEnabled: value })}
            label="Opt in to people search"
            hint={
              peopleSearchAvailable
                ? 'Faces stay on this machine. Turn it off to stop grouping people.'
                : 'Not available in this build. The backend has no people-search command yet, so the toggle stays off and nothing is claimed to work.'
            }
          />
          {!peopleSearchAvailable ? (
            <p className="warn-row">
              <AlertIcon size={14} /> Unavailable in this build.
            </p>
          ) : null}
        </section>

        <section className="sheet-section">
          <h3>Privacy</h3>
          <p className="setting-hint">
            No account, no trial, no server. Indexing and search run on this machine and the app makes no
            network requests while you use it.
          </p>
        </section>
      </div>
    </section>
  );
}