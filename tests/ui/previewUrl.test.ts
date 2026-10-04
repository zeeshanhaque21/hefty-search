import { describe, expect, it } from 'vitest';

import { rejectionMessage, safePreviewUrl, vetPreviewUrl } from '../../src/lib/previewUrl';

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