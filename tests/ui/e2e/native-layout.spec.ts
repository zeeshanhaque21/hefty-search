import { expect, test, type Locator, type Page } from '@playwright/test';

/**
 * The configured native window.
 *
 * 720x460 is what src-tauri actually configures, and at that height the desktop
 * layout does not fit: the panel sat 190px down to match a 701px reference
 * frame, so an open filter row put the results sheet bottom at 581 and the
 * Backpack button off screen entirely.
 *
 * This asserts the whole flow stays inside the viewport with the filter row
 * open, that every filter control is genuinely hit-testable rather than merely
 * present, that the results scroll far enough to show a complete thumbnail and
 * its label, and that both sheets open and Escape closes them.
 *
 * The `:has(...)` selector below is Chromium-only and lives in the test, never
 * in production CSS.
 */

const VIEWPORT = { width: 720, height: 460 };

const RESULTS = '.panel:has(.panel-main)';
const SCROLL_PORT = '.panel:has(.panel-main) .panel-body';

async function boxOf(page: Page, selector: string): Promise<{ top: number; bottom: number }> {
  const box = await page.locator(selector).boundingBox();
  expect(box, `${selector} has a rendered box`).not.toBeNull();
  return { top: box!.y, bottom: box!.y + box!.height };
}

/** Everything the panel draws has to sit inside the window, top to bottom. */
async function assertFits(page: Page) {
  for (const selector of ['.pill', RESULTS, '.panel-tail']) {
    const box = await boxOf(page, selector);
    expect(box.top, `${selector} top`).toBeGreaterThanOrEqual(0);
    expect(box.bottom, `${selector} bottom`).toBeLessThanOrEqual(VIEWPORT.height);
  }
  const width = await page.locator('.pill').boundingBox();
  expect(width!.x).toBeGreaterThanOrEqual(0);
  expect(width!.x + width!.width).toBeLessThanOrEqual(VIEWPORT.width);
}

/**
 * A control is reachable only if the browser hands the click to it. Checking
 * bounding boxes alone would pass for a control sitting under the results
 * sheet, which is exactly the overlay defect this file keeps out.
 */
async function assertHitTestable(control: Locator, label: string) {
  const box = await control.boundingBox();
  expect(box, `${label} has a box`).not.toBeNull();
  expect(box!.height, `${label} is not collapsed`).toBeGreaterThan(16);
  expect(box!.y, `${label} is on screen`).toBeGreaterThanOrEqual(0);
  expect(box!.y + box!.height, `${label} is on screen`).toBeLessThanOrEqual(VIEWPORT.height);

  const hit = await control.evaluate(
    (node, [x, y]) => {
      const el = node.ownerDocument.elementFromPoint(Math.round(x), Math.round(y));
      return el !== null && node.contains(el);
    },
    [box!.x + box!.width / 2, box!.y + box!.height / 2] as const,
  );
  expect(hit, `${label} receives the click at its own centre`).toBe(true);
}

/**
 * `toBeVisible()` is not enough for a floating overlay: an element painted
 * behind another still counts as visible to Playwright. This asks what is
 * actually on top at the target's own centre, which is how the metadata overlay
 * was caught rendering underneath the results sheet while its assertions passed.
 */
async function assertOnTopAtCentre(control: Locator, label: string) {
  const box = await control.boundingBox();
  expect(box, `${label} has a box`).not.toBeNull();
  const onTop = await control.evaluate(
    (node, [x, y]) => {
      const el = node.ownerDocument.elementFromPoint(Math.round(x), Math.round(y));
      return el !== null && node.contains(el);
    },
    [box!.x + box!.width / 2, box!.y + box!.height / 2] as const,
  );
  expect(onTop, `${label} is painted on top at its own centre`).toBe(true);
}

test('panel remains usable at the configured native viewport', async ({ page }) => {
  await page.setViewportSize(VIEWPORT);
  await page.goto('/');
  const field = page.getByRole('combobox', { name: /search your library/i });
  await expect(field).toBeVisible();
  await assertFits(page);
  await page.screenshot({ path: '.local/ui-native-layout/01-resting.png' });

  // The synthetic-data label stays honest and must not sit on the pill.
  const banner = await boxOf(page, '.banner');
  const pill = await boxOf(page, '.pill');
  expect(banner.bottom, 'banner clears the pill').toBeLessThanOrEqual(pill.top);
  await expect(page.getByText(/synthetic fixture preview/i)).toBeVisible();

  await field.fill('bridge');
  await expect(page.getByRole('listbox', { name: 'Images' })).toBeVisible();
  await assertFits(page);
  await page.screenshot({ path: '.local/ui-native-layout/02-results.png' });

  // The step that failed: the filter row open, everything still inside.
  await page.getByRole('button', { name: 'Show filters' }).click();
  await expect(page.getByLabel(/date scope/i)).toBeVisible();
  await assertFits(page);

  for (const [label, locator] of [
    ['kind chip', page.locator('.chips .chip').first()],
    ['folder scope', page.getByLabel(/folder scope/i)],
    ['date scope', page.getByLabel(/date scope/i)],
    ['sort order', page.getByLabel(/sort order/i)],
    ['settings', page.getByRole('button', { name: /^settings$/i })],
  ] as const) {
    await assertHitTestable(locator, label);
  }

  await page.screenshot({ path: '.local/ui-native-layout/03-filters-open.png' });
});

test('results scroll far enough to show a whole thumbnail and its label', async ({ page }) => {
  await page.setViewportSize(VIEWPORT);
  await page.goto('/');
  const field = page.getByRole('combobox', { name: /search your library/i });
  await field.fill('bridge');
  await expect(page.getByRole('listbox', { name: 'Images' })).toBeVisible();
  await page.getByRole('button', { name: 'Show filters' }).click();
  await expect(page.getByLabel(/date scope/i)).toBeVisible();

  const port = await boxOf(page, SCROLL_PORT);
  const thumb = await page.locator('.group-row .thumb').first().boundingBox();
  const label = await page.locator('.card-label').first().boundingBox();
  expect(thumb!.height, 'thumbnail keeps the reference 104px').toBeGreaterThanOrEqual(104);

  // Unscrolled, the first row is a whole thumbnail and not a sliver.
  expect(thumb!.y, 'thumbnail top inside the scroll port').toBeGreaterThanOrEqual(port.top - 1);
  expect(thumb!.y + thumb!.height, 'thumbnail fully inside the scroll port').toBeLessThanOrEqual(
    port.bottom + 1,
  );
  expect(label!.y + label!.height, 'file name fully inside the scroll port').toBeLessThanOrEqual(
    port.bottom + 1,
  );

  // And there is real scroll range, so the rest of the strip is reachable.
  const range = await page
    .locator(SCROLL_PORT)
    .evaluate((node) => node.scrollHeight - node.clientHeight);
  expect(range, 'results scroll').toBeGreaterThan(0);
});

test('expanded filter metadata keeps the native-size results usable', async ({ page }) => {
  await page.setViewportSize(VIEWPORT);
  await page.goto('/');
  await page.getByRole('combobox', { name: /search your library/i }).fill('bridge');
  await expect(page.getByRole('listbox', { name: 'Images' })).toBeVisible();
  await page.getByRole('button', { name: 'Show filters' }).click();
  const disclosure = page.locator('.filter-meta summary');
  await assertHitTestable(disclosure, 'metadata disclosure');
  await disclosure.click();
  await expect(page.getByText(/⌥Space preview/)).toBeVisible();
  await page.screenshot({ path: '.local/native-layout/06-expanded-metadata.png' });
  await assertFits(page);
  const port = await boxOf(page, SCROLL_PORT);
  const thumb = await page.locator('.group-row .thumb').first().boundingBox();
  const label = await page.locator('.card-label').first().boundingBox();
  expect(thumb!.y + thumb!.height, 'expanded metadata leaves the thumbnail usable').toBeLessThanOrEqual(port.bottom + 1);
  expect(label!.y + label!.height, 'expanded metadata leaves the filename readable').toBeLessThanOrEqual(port.bottom + 1);

  /*
   * The overlay costs no layout, so the results must land on exactly the same
   * numbers with the metadata closed and open. Asserting equality rather than
   * another threshold is what proves it is a float and not a squeeze.
   */
  const closedThumbBottom = thumb!.y + thumb!.height;
  const closedPortHeight = port.bottom - port.top;
  await disclosure.click();
  await expect(page.getByText(/⌥Space preview/)).toBeHidden();
  const closedAgain = await boxOf(page, SCROLL_PORT);
  const thumbAgain = await page.locator('.group-row .thumb').first().boundingBox();
  expect(
    Math.round(thumbAgain!.y + thumbAgain!.height),
    'thumbnail lands in the same place with metadata closed again',
  ).toBe(Math.round(closedThumbBottom));
  expect(
    Math.round(closedAgain.bottom - closedAgain.top),
    'scroll port height is unchanged by the metadata',
  ).toBe(Math.round(closedPortHeight));

  // And the overlay itself never runs off the window, and is really on top.
  await disclosure.click();
  await expect(page.getByText(/⌥Space preview/)).toBeVisible();
  // `toBeVisible()` is not enough for a float: an element painted behind another
  // still counts as visible to Playwright, which is exactly how the overlay
  // shipped underneath the results sheet with every assertion still green.
  await assertOnTopAtCentre(page.locator('.filter-detail-body'), 'expanded metadata');
  for (const line of [/^\d+ matches/, /Indexing .+ · models/, /⌥Space preview/]) {
    await assertOnTopAtCentre(page.getByText(line), `metadata line ${String(line)}`);
  }
  const overlay = await boxOf(page, '.filter-detail-body');
  expect(overlay.top, 'overlay starts below the filter row').toBeGreaterThan(0);
  expect(overlay.bottom, 'overlay stays inside the window').toBeLessThanOrEqual(VIEWPORT.height);
  await page.screenshot({ path: '.local/ui-native-metadata/03-overlay-bounds.png' });
});

test('both sheets open and Escape closes them at the native viewport', async ({ page }) => {
  await page.setViewportSize(VIEWPORT);
  await page.goto('/');
  await page.getByRole('combobox', { name: /search your library/i }).click();
  await page.getByRole('button', { name: 'Show filters' }).click();

  await page.getByRole('button', { name: /indexing and folders/i }).click();
  await expect(page.getByRole('region', { name: /indexing/i })).toBeVisible();
  await assertFits(page);
  await page.screenshot({ path: '.local/ui-native-layout/04-indexing.png' });
  // Collapsing the filter row unmounts the focused button, which used to drop
  // focus onto <body> and kill every panel key handler.
  await page.keyboard.press('Escape');
  await expect(page.getByRole('region', { name: /indexing/i })).toBeHidden();

  await page.getByRole('button', { name: 'Show filters' }).click();
  await page.getByRole('button', { name: /^settings$/i }).click();
  await expect(page.getByRole('region', { name: /settings/i })).toBeVisible();
  await assertFits(page);
  await page.screenshot({ path: '.local/ui-native-layout/05-settings.png' });
  await page.keyboard.press('Escape');
  await expect(page.getByRole('region', { name: /settings/i })).toBeHidden();
});
