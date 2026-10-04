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

/**
 * The backend's own protocol for indexed media bytes.
 *
 * `media::MEDIA_SCHEME` in `src-tauri/src/media.rs`. It is a custom scheme with a
 * fixed shape: no path of any kind, only the opaque record id, which the store
 * spells `[a-z0-9#]` with `#` percent encoded as `%23` to keep it out of the
 * fragment position. The consumer has to accept exactly what that producer emits
 * and nothing shaped like it.
 */
const MEDIA_SCHEME = 'hefty-media';

/** Windows and Android map the same scheme onto this loopback host. */
const MEDIA_MAPPED_HOST = `${MEDIA_SCHEME}.localhost`;

/**
 * One opaque id, in the producer's own alphabet: lowercase alphanumerics with
 * `%23` as the one permitted escape.
 *
 * Anchored and total, so no decode loop is needed and nothing outside the
 * alphabet can turn into a second path segment, a traversal, or a query.
 */
const OPAQUE_ID = /^[a-z0-9]+(?:%23[a-z0-9]+)*$/;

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

/**
 * The path exactly as the caller wrote it, boundaries only.
 *
 * This is not decoding anything. `new URL` resolves `.` and `..` for a
 * non-special scheme, so `hefty-media://localhost/../secrets` comes back with a
 * harmless `pathname` of `/secrets`; judging the parsed path alone would accept a
 * URL whose literal text walks out of the id. The raw text still has to satisfy
 * the same shape the parsed path would.
 */
function rawPath(url: string): string {
  const authorityStart = url.indexOf('://');
  if (authorityStart < 0) return '';
  const authority = url.slice(authorityStart + 3);
  const slash = authority.indexOf('/');
  if (slash < 0) return '';
  const rest = authority.slice(slash);
  const boundary = rest.search(/[?#]/);
  return boundary < 0 ? rest : rest.slice(0, boundary);
}

/**
 * The `hefty-media` target schema, checked with the standard URL parser and
 * nothing else.
 *
 * The host has to be the one this scheme maps to, the path has to be exactly one
 * opaque id, and a fragment, a query or credentials all mean the URL is no
 * longer the thing the backend minted. The verdict returns the caller's string
 * unchanged, `%23` intact: rewriting the id to "clean it up" would destroy the
 * occurrence identity the handler needs.
 */
function vetMediaTarget(parsed: URL, url: string): UrlVerdict {
  const host = parsed.hostname.toLowerCase();
  const custom = parsed.protocol === `${MEDIA_SCHEME}:`;
  const mapped =
    (parsed.protocol === 'http:' || parsed.protocol === 'https:') && host === MEDIA_MAPPED_HOST;

  if (!custom && !mapped) return { ok: false, reason: 'remote-host' };
  if (custom && host !== 'localhost') return { ok: false, reason: 'remote-host' };

  if (parsed.username !== '' || parsed.password !== '') return { ok: false, reason: 'malformed' };
  if (parsed.hash !== '') return { ok: false, reason: 'malformed' };
  if (parsed.search !== '') return { ok: false, reason: 'malformed' };
  // `%2F` and `%00` stay visible here as the malformed input they are.
  if (!OPAQUE_ID.test(rawPath(url).slice(1))) return { ok: false, reason: 'malformed' };

  return { ok: true, url };
}

function vet(raw: string | undefined, allowMediaScheme: boolean): UrlVerdict {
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

  if (allowMediaScheme && parsed.protocol === `${MEDIA_SCHEME}:`) {
    return vetMediaTarget(parsed, url);
  }

  if (parsed.protocol === 'http:' || parsed.protocol === 'https:') {
    if (parsed.hostname.toLowerCase() === MEDIA_MAPPED_HOST) {
      // The Windows/Android form of the media scheme is a real media source, not
      // an image, so it never satisfies the poster check.
      return allowMediaScheme ? vetMediaTarget(parsed, url) : { ok: false, reason: 'scheme' };
    }
    return isLoopbackHost(parsed.hostname) ? { ok: true, url } : { ok: false, reason: 'remote-host' };
  }

  // file:, javascript:, ftp:, chrome-extension: and anything else are refused.
  return { ok: false, reason: 'scheme' };
}

/** The vetted media source for `<audio>`, `<video>` and `<img>` previews. */
export function vetPreviewUrl(raw: string | undefined): UrlVerdict {
  return vet(raw, true);
}

/**
 * The vetted poster for a video element, vetted separately from `localUrl`.
 *
 * The sealed frame is an image, so it is held to the image rules: a media URL, an
 * HTML payload or an SVG data URL cannot become a poster whatever the source
 * URL looks like.
 */
export function vetPreviewImageUrl(raw: string | undefined): UrlVerdict {
  return vet(raw, false);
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