import { expect, test, type Locator, type Page } from '@playwright/test';

/**
 * Real browser media preview, against the project's own fixture files.
 *
 * What this proves and what it does not:
 *
 * - It DOES prove that Chromium decodes the real `clip-001.mp4` and
 *   `audio-001.wav` bytes, that the panel seeks to the occurrence offset the
 *   index carried, and that the pixels painted at that offset are the frame the
 *   file really contains.
 * - It does NOT prove anything about the `hefty-media` custom protocol, the Rust
 *   handler, range serving, CSP, the IPC bridge, or native playback. The fixture
 *   seam serves these two files over the dev server's own loopback HTTP because
 *   a browser cannot run the Rust protocol. PROTOCOL NOT EXERCISED.
 *
 * The fixture backend enters that mode with `?fixtureMedia=1`, which is off by
 * default and invents no transcript, duration or offset.
 *
 * `tests/ui/e2e` is type-checked by two projects at once, one without the DOM
 * library and one without node types, so every browser global below is reached
 * through a structural cast, exactly as the existing specs do.
 */

const OUT = 'docs/evidence/browser-media';

/** Clip facts read from the files themselves with ffprobe, asserted not assumed. */
const CLIP_SECONDS = 14;
const AUDIO_SECONDS = 8.761438;
const VIDEO_OFFSET = 7.5;

/** Structural view of the PNG bytes Playwright returns. No node types in scope. */
interface PngBytes {
  length: number;
  [index: number]: number;
}

function identicalPng(left: unknown, right: unknown): boolean {
  const a = left as PngBytes;
  const b = right as PngBytes;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

interface MediaState {
  duration: number;
  currentTime: number;
  paused: boolean;
  readyState: number;
  /** True while the browser is moving the playhead. Not an element-state proxy
   * for "painted", which is why the settle gate also compares renders. */
  seeking: boolean;
  error: { code: number } | null;
}

type MediaShape = MediaState & {
  getBoundingClientRect(): { x: number; y: number; width: number; height: number };
  getAttribute(name: string): string | null;
  contains(other: unknown): boolean;
};

/** The element's own decoded state. `readyState >= 2` means a real frame exists. */
async function decoded(media: Locator): Promise<MediaState> {
  await expect
    .poll(() =>
      media.evaluate((node) => (node as unknown as MediaState).readyState),
    )
    .toBeGreaterThanOrEqual(2);
  return media.evaluate((node) => {
    const element = node as unknown as MediaState;
    return {
      duration: element.duration,
      currentTime: element.currentTime,
      paused: element.paused,
      readyState: element.readyState,
      seeking: element.seeking,
      error: element.error,
    };
  });
}

function seekNow(media: Locator) {
  return media.evaluate((node) => (node as unknown as MediaState).currentTime);
}

/**
 * Waits until the element is genuinely ready at `seconds`, and then until the
 * PAINTED SURFACE has stopped changing.
 *
 * The element state is necessary and not sufficient, and the earlier captures
 * proved why. `readyState >= 2`, `seeking === false` and `currentTime === 7.5`
 * were all true within a few milliseconds of the seek, and the screenshot taken
 * then still carried Chromium's buffering arc across the middle of the frame.
 * Nothing readable on the element distinguishes that moment from the settled one:
 * `requestVideoFrameCallback` never fires for a paused video, because no new frame
 * is ever presented, and `getVideoPlaybackQuality()` reports nothing here.
 *
 * So the second half of the gate is the paint itself: two screenshots compared
 * byte for byte. Measured, the element render is identical at 800ms and 1600ms and
 * differs at 0ms and 400ms, so this is a stability check with a real threshold
 * rather than a sleep for looks. It fails loudly if the surface never settles
 * instead of quietly producing a hollow green.
 *
 * Nothing is hidden to achieve it: the native controls stay, no CSS is injected,
 * nothing is cropped and the poster is not overlaid. A glyph that refused to clear
 * would be reported as a glyph, not edited out.
 */
async function settledAt(media: Locator, seconds: number) {
  await expect
    .poll(
      () =>
        media.evaluate((node, target) => {
          const element = node as unknown as MediaState;
          return (
            element.readyState >= 4 &&
            !element.seeking &&
            Math.abs(element.currentTime - target) < 0.25
          );
        }, seconds),
      { timeout: 15_000, message: `the element settles on ${seconds}s` },
    )
    .toBe(true);

  let previous = await media.screenshot();
  await expect
    .poll(
      async () => {
        await new Promise((resolve) => setTimeout(resolve, 250));
        const next = await media.screenshot();
        const same = identicalPng(previous, next);
        previous = next;
        return same;
      },
      { timeout: 15_000, message: 'the painted surface stops changing' },
    )
    .toBe(true);

  // Re-assert the state after the wait, so a stable WRONG frame cannot pass.
  const final = await media.evaluate((node) => {
    const element = node as unknown as MediaState;
    return { readyState: element.readyState, seeking: element.seeking, currentTime: element.currentTime };
  });
  expect(final.seeking, 'still not seeking when photographed').toBe(false);
  expect(Math.abs(final.currentTime - seconds)).toBeLessThan(0.25);
}

async function openFixture(page: Page, query: string, fileName: string) {
  await page.goto('/?fixtureMedia=1');
  const field = page.getByRole('combobox', { name: /search your library/i });
  await field.click();
  await field.fill(query);
  const card = page.getByRole('option', { name: new RegExp(fileName.replace('.', '\\.')) });
  await expect(card).toBeVisible();
  await card.click();
  await expect(page.getByRole('complementary', { name: /preview/i })).toBeVisible();
  return field;
}

test('a real clip decodes, seeks to the occurrence, and paints that frame', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));

  const field = await openFixture(page, 'sunset', 'sunset-clip.mov');
  const video = page.locator('video.preview-video');
  await expect(video).toBeVisible();

  const state = await decoded(video);
  expect(state.error, 'the clip reported no media error').toBeNull();
  // The real file's own duration, not a number this test wrote.
  expect(state.duration).toBeCloseTo(CLIP_SECONDS, 1);

  // The offset the synthetic index already carried, applied once by the player.
  await expect.poll(() => seekNow(video)).toBeGreaterThan(VIDEO_OFFSET - 1);
  expect(await seekNow(video)).toBeCloseTo(VIDEO_OFFSET, 1);
  // Nothing plays until the person asks.
  expect(state.paused, 'the clip waits at the hit instead of playing').toBe(true);
  await expect(video).not.toHaveAttribute('autoplay', /[\s\S]/);
  await expect(page.getByText('Frame at 0:07')).toBeVisible();

  // Settled on the seeked frame before anything is photographed. This runs
  // before the pixel assertions below and before every screenshot.
  await settledAt(video, VIDEO_OFFSET);

  // The sealed frame really is an image in this browser, not just a valid src.
  const posterDecoded = await video.evaluate(async (node) => {
    const element = node as unknown as MediaShape;
    const view = globalThis as unknown as {
      Image: new () => { src: string; naturalWidth: number; decode(): Promise<void> };
    };
    const src = element.getAttribute('poster');
    if (!src) return false;
    const image = new view.Image();
    image.src = src;
    try {
      await image.decode();
    } catch {
      return false;
    }
    return image.naturalWidth > 0;
  });
  expect(posterDecoded, 'the poster frame decodes as a real image').toBe(true);

  // The pixels painted at 7.5s are the geometric second scene, not the planet
  // from the first six seconds. Read out of the decoded video itself, so this is
  // a real frame rather than the poster or a CSS background.
  //
  // The shape of the assertion is the point: the second scene is a solid axis
  // aligned blue RECTANGLE, so the blue mask must fill its own bounding box and
  // the middle scanline must be one unbroken run. The first scene is a clouded
  // planet, which is measured in the same test below and lands nowhere near it.
  const measureFrame = (node: unknown) => {
    const view = globalThis as unknown as {
      document: {
        createElement(tag: string): {
          width: number;
          height: number;
          getContext(kind: string): {
            drawImage(source: unknown, x: number, y: number, w: number, h: number): void;
            getImageData(x: number, y: number, w: number, h: number): { data: number[] };
          } | null;
        };
      };
    };
    const canvas = view.document.createElement('canvas');
    canvas.width = 64;
    canvas.height = 64;
    const context = canvas.getContext('2d');
    if (!context) return null;
    context.drawImage(node, 0, 0, 64, 64);
    const { data } = context.getImageData(0, 0, 64, 64);
    const isBlue = (x: number, y: number) => {
      const i = (y * 64 + x) * 4;
      const r = data[i] ?? 0;
      const g = data[i + 1] ?? 0;
      const b = data[i + 2] ?? 0;
      return b > 180 && r < 130 && b - g > 40;
    };
    let blue = 0;
    let minX = 64;
    let maxX = -1;
    let minY = 64;
    let maxY = -1;
    for (let y = 0; y < 64; y += 1) {
      for (let x = 0; x < 64; x += 1) {
        if (!isBlue(x, y)) continue;
        blue += 1;
        if (x < minX) minX = x;
        if (x > maxX) maxX = x;
        if (y < minY) minY = y;
        if (y > maxY) maxY = y;
      }
    }
    let longestRun = 0;
    let run = 0;
    for (let x = 0; x < 64; x += 1) {
      run = isBlue(x, 32) ? run + 1 : 0;
      if (run > longestRun) longestRun = run;
    }
    const boxArea = blue === 0 ? 0 : (maxX - minX + 1) * (maxY - minY + 1);
    return {
      blueFraction: blue / 4096,
      // How completely the blue fills its own bounding box: 1 is a solid shape.
      fill: blue === 0 ? 0 : blue / boxArea,
      longestRun,
    };
  };

  const seekTo = async (seconds: number) => {
    await video.evaluate((node, time) => {
      (node as unknown as { currentTime: number }).currentTime = time;
    }, seconds);
    await expect
      .poll(() =>
        video.evaluate((node) => Math.abs((node as unknown as MediaState).currentTime - 0) > 0),
      )
      .toBe(true);
  };

  const geometric = await video.evaluate(measureFrame);
  expect(geometric, 'the decoded video painted into a canvas').not.toBeNull();
  // The blue square fills most of the middle of the frame.
  expect(geometric!.blueFraction).toBeGreaterThan(0.3);
  // A solid rectangle, not a cloud: its mask completely fills its bounding box
  // and the middle scanline crosses it without a break.
  expect(geometric!.fill, 'the blue region is a filled rectangle').toBeGreaterThan(0.98);
  expect(geometric!.longestRun, 'one unbroken blue run across the middle').toBeGreaterThan(30);

  // The painted pixels, as an artifact to look at rather than a claim about
  // them. Both are taken after the settle gate above.
  await video.screenshot({ path: `${OUT}/decoded-frame.png` });
  await page.screenshot({ path: `${OUT}/video-occurrence.png` });

  // Contrast, measured the same way at 2s inside the first scene, so the numbers
  // above are shown to discriminate rather than to match a constant.
  await seekTo(2);
  await page.waitForTimeout(300);
  const planet = await video.evaluate(measureFrame);
  expect(
    planet!.blueFraction,
    'the first scene is not the blue rectangle, so the check above discriminates',
  ).toBeLessThan(geometric!.blueFraction / 2);

  // Escape closes and hands focus back rather than stranding it on the body.
  await field.press('Escape');
  await expect(page.getByRole('complementary', { name: /preview/i })).toBeHidden();
  await expect(field).toBeFocused();

  expect(errors).toEqual([]);
});

test('real audio reports its own duration and only plays on request', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));

  await openFixture(page, 'voice', 'voice-memo-bridge.m4a');
  const audio = page.locator('audio.preview-audio');
  await expect(audio).toBeVisible();

  const state = await decoded(audio);
  expect(state.error, 'the audio reported no media error').toBeNull();
  expect(state.duration).toBeCloseTo(AUDIO_SECONDS, 2);
  // No autoplay: the utterance start, zero, is where it waits.
  expect(state.paused, 'audio waits instead of playing itself').toBe(true);
  expect(state.currentTime).toBe(0);
  await expect(audio).not.toHaveAttribute('autoplay', /[\s\S]/);

  // A real click on the audio element, near its left edge where the native
  // control bar's play button sits. That is the gesture a person makes; no
  // programmatic `play()` and no synthesised event, so a browser that refuses to
  // start without a gesture fails here instead of quietly proving nothing.
  const box = await audio.boundingBox();
  await audio.click({ position: { x: 10, y: Math.round((box?.height ?? 54) / 2) } });
  await expect.poll(() => seekNow(audio)).toBeGreaterThan(0);
  expect(
    await audio.evaluate((node) => (node as unknown as MediaState).paused),
    'the click actually started playback',
  ).toBe(false);

  // Deliberately NOT the byte-stability gate used for the video. This is playing
  // audio, so its control bar clock advances and the surface never settles; asking
  // it to be stable would either hang or fake a pause. What proves it is real is
  // the transport state and the clock moving, both read back below.
  await expect
    .poll(() => seekNow(audio))
    .toBeGreaterThanOrEqual(0.3);
  const playing = await audio.evaluate((node) => {
    const element = node as unknown as MediaState;
    return { paused: element.paused, currentTime: element.currentTime, readyState: element.readyState };
  });
  expect(playing.paused, 'still playing when photographed').toBe(false);

  await page.screenshot({ path: `${OUT}/audio-user-playback.png` });
  expect(errors).toEqual([]);
});

/**
 * A COMPACT BROWSER viewport of 720x460, the size the desktop window is
 * configured to, laid out by the browser rather than by the OS. No native window
 * is rendered here and no native chrome is proven.
 *
 * With a preview open the sheet becomes two stacked regions, so this proves the
 * media controls are on screen, hit testable at their own centres, and inside the
 * viewport. At this height the results strip is deliberately not rendered: a
 * 14px sliver of thumbnails is not a usable result. The position indicator and
 * the step buttons still move through results.
 */
test('the media preview fits the compact 720x460 browser viewport', async ({ page }) => {
  await page.setViewportSize({ width: 720, height: 460 });
  const field = await openFixture(page, 'sunset', 'sunset-clip.mov');
  const video = page.locator('video.preview-video');
  await expect(video).toBeVisible();
  await decoded(video);
  await settledAt(video, VIDEO_OFFSET);

  const viewport = page.viewportSize();
  const box = await video.boundingBox();
  expect(box, 'the video has a box').not.toBeNull();
  expect(box!.y).toBeGreaterThanOrEqual(0);
  expect(box!.y + box!.height, 'the video is inside the window').toBeLessThanOrEqual(
    viewport!.height,
  );

  // What is on top at the video's own centre is the video, not a cover.
  const onTop = await video.evaluate((node) => {
    const element = node as unknown as MediaShape;
    const view = globalThis as unknown as {
      document: { elementFromPoint(x: number, y: number): unknown };
    };
    const rect = element.getBoundingClientRect();
    const hit = view.document.elementFromPoint(rect.x + rect.width / 2, rect.y + rect.height / 2);
    return hit !== null && element.contains(hit);
  });
  expect(onTop, 'the video is hit testable at its own centre').toBe(true);

  // The caption naming the seeked position has to be visible without scrolling.
  // A video sized off the viewport rather than off the space it was given pushed
  // it out of the preview body entirely while every other assertion still passed.
  const caption = page.locator('.media-caption');
  await expect(caption).toBeVisible();
  const captionBox = await caption.boundingBox();
  const bodyBox = await page.locator('.preview-body').boundingBox();
  expect(captionBox!.y + captionBox!.height, 'the caption clears the preview body').toBeLessThanOrEqual(
    bodyBox!.y + bodyBox!.height,
  );

  // The close control is what both Escape and the mouse need.
  const close = page.getByRole('button', { name: 'Close preview' });
  await expect(close).toBeVisible();
  const closeBox = await close.boundingBox();
  expect(closeBox!.y + closeBox!.height, 'the close control is inside the window').toBeLessThanOrEqual(
    viewport!.height,
  );

  // The Backpack stays reachable below the sheet: the preview pushed nothing out.
  await expect(page.getByRole('button', { name: 'Backpack' })).toBeVisible();

  await page.screenshot({ path: `${OUT}/compact-720x460.png` });
  await field.press('Escape');
  await expect(page.getByRole('complementary', { name: /preview/i })).toBeHidden();
});