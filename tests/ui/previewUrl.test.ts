import { describe, expect, it } from 'vitest';

import {
  rejectionMessage,
  safePreviewUrl,
  vetPreviewImageUrl,
  vetPreviewUrl,
} from '../../src/lib/previewUrl';

describe('F8 preview URL allowlist', () => {
  it('allows the schemes a local desktop backend legitimately uses', () => {
    expect(vetPreviewUrl('asset://localhost/abc123')).toEqual({ ok: true, url: 'asset://localhost/abc123' });
    expect(safePreviewUrl('blob:http://127.0.0.1:1420/9f0e-1234')).toBeTruthy();
    expect(safePreviewUrl('data:image/png;base64,iVBORw0KGgo=')).toBe('data:image/png;base64,iVBORw0KGgo=');
    expect(safePreviewUrl('data:image/webp;base64,UklGRg==')).toBeTruthy();
  });

  it('allows Tauri loopback http and https forms', () => {
    expect(safePreviewUrl('http://asset.localhost/thumb/1')).toBe('http://asset.localhost/thumb/1');
    expect(safePreviewUrl('https://asset.localhost/thumb/1')).toBeTruthy();
    expect(safePreviewUrl('http://127.0.0.1:1420/blob')).toBeTruthy();
    expect(safePreviewUrl('http://localhost:1420/blob')).toBeTruthy();
    expect(safePreviewUrl('http://[::1]:1420/blob')).toBeTruthy();
  });

  it('refuses remote hosts over http and https', () => {
    expect(vetPreviewUrl('https://example.com/cat.jpg')).toEqual({ ok: false, reason: 'remote-host' });
    expect(vetPreviewUrl('http://10.0.0.5/cat.jpg')).toEqual({ ok: false, reason: 'remote-host' });
    expect(vetPreviewUrl('http://169.254.169.254/latest/meta-data')).toEqual({ ok: false, reason: 'remote-host' });
  });

  it('refuses file and script bearing schemes', () => {
    expect(vetPreviewUrl('file:///etc/passwd').ok).toBe(false);
    expect(vetPreviewUrl('javascript:alert(1)').ok).toBe(false);
    expect(vetPreviewUrl('chrome-extension://abc/x.png').ok).toBe(false);
    expect(vetPreviewUrl('ftp://127.0.0.1/x.png').ok).toBe(false);
  });

  it('refuses scriptable and sniffing data URLs', () => {
    expect(vetPreviewUrl('data:text/html,<script>alert(1)</script>').ok).toBe(false);
    expect(vetPreviewUrl('data:image/svg+xml,<svg onload=alert(1)>').ok).toBe(false);
    expect(vetPreviewUrl('data:application/javascript,alert(1)').ok).toBe(false);
    // No declared media type would sniff.
    expect(vetPreviewUrl('data:,hello').ok).toBe(false);
    expect(vetPreviewUrl('data:image/png,<svg onload=alert(1)>').ok).toBe(false);
  });

  it('reports empty and malformed input without throwing', () => {
    expect(vetPreviewUrl(undefined).ok).toBe(false);
    expect(vetPreviewUrl('').ok).toBe(false);
    expect(vetPreviewUrl('   ').ok).toBe(false);
    expect(vetPreviewUrl('http://').ok).toBe(false);
  });

  it('explains every rejection in user wording', () => {
    for (const reason of ['empty', 'data-type', 'remote-host', 'malformed', 'scheme'] as const) {
      expect(rejectionMessage(reason)).toMatch(/metadata|not provided|not loaded|only metadata/i);
    }
  });
});

/**
 * The backend serves indexed media bytes over its own scheme, `hefty-media`,
 * producing `hefty-media://localhost/{id}` on macOS/Linux/iOS and the mapped
 * `http(s)://hefty-media.localhost/{id}` on Windows/Android. Both forms have to
 * be loadable, and nothing else under either scheme may be.
 */
describe('native media scheme allowlist', () => {
  it('allows the platform form the backend actually produces', () => {
    expect(vetPreviewUrl('hefty-media://localhost/fixture7')).toEqual({
      ok: true,
      url: 'hefty-media://localhost/fixture7',
    });
    expect(vetPreviewUrl('http://hefty-media.localhost/fixture7').ok).toBe(true);
    expect(vetPreviewUrl('https://hefty-media.localhost/fixture7').ok).toBe(true);
  });

  it('keeps the percent encoded occurrence separator instead of decoding it', () => {
    // A timed id is `{recordId}#{ordinal}`. A raw `#` would start a fragment and
    // the handler would lose the occurrence, so the encoded separator has to
    // survive the round trip rather than being normalised away or stripped.
    const verdict = vetPreviewUrl('hefty-media://localhost/abc123%230');
    expect(verdict).toEqual({ ok: true, url: 'hefty-media://localhost/abc123%230' });
    expect(verdict.ok && verdict.url).toContain('%23');
    expect(verdict.ok && new URL(verdict.url).pathname).toBe('/abc123%230');
    expect(verdict.ok && new URL(verdict.url).hash).toBe('');
  });

  it('refuses any host other than the one the scheme maps to', () => {
    for (const url of [
      'hefty-media://localhost.evil.test/abc',
      'hefty-media://evil.test/abc',
      'hefty-media://127.0.0.1/abc',
      'http://hefty-media.localhost.evil.test/abc',
      'http://media.localhost/abc',
      'http://localhost.hefty-media/abc',
    ]) {
      expect(vetPreviewUrl(url).ok, url).toBe(false);
    }
  });

  it('refuses any path that is not a single opaque id', () => {
    for (const url of [
      'hefty-media://localhost/',
      'hefty-media://localhost//etc/passwd',
      'hefty-media://localhost/a/b',
      'hefty-media://localhost/../secrets',
      'hefty-media://localhost/./abc',
      'hefty-media://localhost/%2Fetc',
      'hefty-media://localhost/abc%00',
      'hefty-media://localhost/ABC',
      'hefty-media://localhost/abc%3F',
    ]) {
      expect(vetPreviewUrl(url).ok, url).toBe(false);
    }
  });

  it('refuses fragments, queries and credentials on a media URL', () => {
    for (const url of [
      'hefty-media://localhost/abc123#0',
      'hefty-media://localhost/abc123?path=/etc/passwd',
      'hefty-media://user:pass@localhost/abc123',
      'http://hefty-media.localhost/abc123#0',
      'http://hefty-media.localhost/abc123?x=1',
    ]) {
      expect(vetPreviewUrl(url).ok, url).toBe(false);
    }
  });

  it('still refuses other custom schemes outright', () => {
    for (const url of [
      'my-media://localhost/abc',
      'hefty-media-files://localhost/abc',
      'data:video/mp4;base64,AAAA',
      'data:audio/wav;base64,AAAA',
    ]) {
      expect(vetPreviewUrl(url).ok, url).toBe(false);
    }
  });
});

/**
 * A sealed frame arrives as a poster for the video element. It is vetted on its
 * own so a media URL, a scriptable data URL or an HTML payload cannot be handed
 * to an `<img>`, whatever `localUrl` says.
 */
describe('preview image allowlist', () => {
  it('allows the sealed frame JPEG the backend re-encodes', () => {
    const jpeg = 'data:image/jpeg;base64,/9j/4AAQSkZJRgABAQAAAQ==';
    expect(vetPreviewImageUrl(jpeg)).toEqual({ ok: true, url: jpeg });
    expect(vetPreviewImageUrl('data:image/png;base64,iVBORw0KGgo=').ok).toBe(true);
    expect(vetPreviewImageUrl('http://127.0.0.1:1420/frame.jpg').ok).toBe(true);
    expect(vetPreviewImageUrl('asset://localhost/thumb').ok).toBe(true);
  });

  it('refuses a media URL or a scriptable payload as a poster', () => {
    for (const url of [
      'hefty-media://localhost/abc123',
      'http://hefty-media.localhost/abc123',
      'data:image/svg+xml,<svg onload=alert(1)>',
      'data:text/html,<script>alert(1)</script>',
      'file:///etc/passwd',
      'https://example.com/frame.jpg',
    ]) {
      expect(vetPreviewImageUrl(url).ok, url).toBe(false);
    }
  });
});