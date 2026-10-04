/**
 * Scheme allowlist for anything the backend hands to a media element.
 *
 * The backend is local and trusted, but a preview URL is still data, and the
 * element it lands in can execute script if the scheme is wrong. Only schemes
 * that can render media and cannot run script are allowed; anything else falls
 * back to metadata.
 */

const ASSET_HOSTS = new Set(['asset.localhost', 'localhost', '127.0.0.1', '[::1]', '::1']);

/** Image media types a `data:` URL may carry. Anything else is rejected. */
const SAFE_IMAGE_MEDIA = /^image\/(png|jpeg|jpg|gif|webp|avif|bmp|x-icon|vnd\.microsoft\.icon)\b/i;

export type RejectedReason = 'empty' | 'scheme' | 'data-type' | 'remote-host' | 'malformed';

/**
 * Loopback hosts in http(s) form. Tauri's asset protocol serves on these, so
 * they are permitted; a remote host is not.
 */
function isLoopbackHost(hostname: string): boolean {
  const host = hostname.toLowerCase();
  if (ASSET_HOSTS.has(host)) return true;
  return /^127\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(host);
}

export type UrlVerdict =
  | { ok: true; url: string }
  | { ok: false; reason: RejectedReason };

export function vetPreviewUrl(raw: string | undefined): UrlVerdict {
  if (!raw || raw.trim() === '') return { ok: false, reason: 'empty' };

  const url = raw.trim();

  if (url.startsWith('asset:')) return { ok: true, url };
  if (url.startsWith('blob:')) return { ok: true, url };

  if (url.startsWith('data:')) {
    const match = url.match(/^data:([^;,]*)[;,]/i);
    const media = match?.[1]?.trim().toLowerCase() ?? '';
    // An omitted media type would sniff, and scriptable types such as
    // text/html or image/svg+xml can execute, so require an explicit safe image.
    if (!SAFE_IMAGE_MEDIA.test(media)) return { ok: false, reason: 'data-type' };
    if (/[<>]/.test(url)) return { ok: false, reason: 'data-type' };
    return { ok: true, url };
  }

  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return { ok: false, reason: 'malformed' };
  }

  if (parsed.protocol === 'http:' || parsed.protocol === 'https:') {
    return isLoopbackHost(parsed.hostname) ? { ok: true, url } : { ok: false, reason: 'remote-host' };
  }

  // file:, javascript:, ftp:, chrome-extension: and anything else are refused.
  return { ok: false, reason: 'scheme' };
}

/** Human wording for the metadata-only fallback. */
export function rejectionMessage(reason: RejectedReason): string {
  switch (reason) {
    case 'empty':
      return 'No preview media was provided, so only metadata is shown.';
    case 'data-type':
      return 'Preview media type is not allowed, so only metadata is shown.';
    case 'remote-host':
      return 'Preview media points off this machine, so it was not loaded.';
    case 'malformed':
      return 'Preview media URL could not be read, so only metadata is shown.';
    case 'scheme':
    default:
      return 'Preview media scheme is not allowed, so only metadata is shown.';
  }
}

/** Convenience: the vetted URL or null, for use directly in a `src`. */
export function safePreviewUrl(raw: string | undefined): string | null {
  const verdict = vetPreviewUrl(raw);
  return verdict.ok ? verdict.url : null;
}