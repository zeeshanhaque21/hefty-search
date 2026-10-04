/** Small display helpers. All locale-aware formatting goes through Intl. */

const UNITS = ['B', 'KB', 'MB', 'GB', 'TB'];

export function formatBytes(bytes: number | undefined): string {
  if (bytes === undefined || !Number.isFinite(bytes) || bytes < 0) return 'unknown size';
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < UNITS.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const digits = value >= 100 ? 0 : 1;
  return `${value.toFixed(digits)} ${UNITS[unit]}`;
}

/** Media offsets: 7s, 1:05, 1:02:03. */
export function formatTimestamp(seconds: number | undefined): string {
  if (seconds === undefined || !Number.isFinite(seconds) || seconds < 0) return '';
  const whole = Math.floor(seconds);
  const hours = Math.floor(whole / 3600);
  const minutes = Math.floor((whole % 3600) / 60);
  const secs = whole % 60;
  const pad = (value: number) => String(value).padStart(2, '0');
  if (hours > 0) return `${hours}:${pad(minutes)}:${pad(secs)}`;
  if (minutes > 0) return `${minutes}:${pad(secs)}`;
  return `${secs}s`;
}

export function formatDuration(seconds: number | undefined): string {
  return formatTimestamp(seconds);
}

export function formatElapsed(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds));
  const minutes = Math.floor(whole / 60);
  const secs = whole % 60;
  return `${minutes}m ${String(secs).padStart(2, '0')}s`;
}

export function formatRate(filesPerSecond: number): string {
  if (!Number.isFinite(filesPerSecond) || filesPerSecond <= 0) return '-';
  if (filesPerSecond < 1) return `${filesPerSecond.toFixed(2)} files/s`;
  if (filesPerSecond < 10) return `${filesPerSecond.toFixed(1)} files/s`;
  return `${Math.round(filesPerSecond)} files/s`;
}

export function formatCount(value: number): string {
  return new Intl.NumberFormat().format(value);
}

export function formatPercent(fraction: number): string {
  const clamped = Math.min(1, Math.max(0, Number.isFinite(fraction) ? fraction : 0));
  return `${Math.round(clamped * 100)}%`;
}

export function formatDateTime(iso: string | undefined): string {
  if (!iso) return 'unknown';
  const at = Date.parse(iso);
  if (Number.isNaN(at)) return 'unknown';
  return new Intl.DateTimeFormat(undefined, {
    dateStyle: 'medium',
    timeStyle: 'short',
  }).format(new Date(at));
}

export function formatDay(iso: string | undefined): string {
  if (!iso) return 'unknown date';
  const at = Date.parse(iso);
  if (Number.isNaN(at)) return 'unknown date';
  return new Intl.DateTimeFormat(undefined, { dateStyle: 'medium' }).format(new Date(at));
}

export function formatDimensions(width: number | undefined, height: number | undefined): string {
  if (!width || !height) return '';
  return `${formatCount(width)} x ${formatCount(height)}`;
}

/** Middle-truncates a long file name so the extension stays readable. */
export function shortenName(name: string, max = 28): string {
  if (name.length <= max) return name;
  const dot = name.lastIndexOf('.');
  const extension = dot > 0 && name.length - dot <= 6 ? name.slice(dot) : '';
  const stem = extension ? name.slice(0, dot) : name;
  const keep = Math.max(4, max - extension.length - 1);
  if (stem.length <= keep) return stem + extension;
  const head = Math.ceil(keep / 2);
  const tail = Math.floor(keep / 2);
  return `${stem.slice(0, head)}…${stem.slice(stem.length - tail)}${extension}`;
}

export function basename(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}