import { expect, test, type Page } from '@playwright/test';

/**
 * The scope row is a collapsed disclosure, matching the reference resting
 * state. Tests reach the select controls by opening it first, which also proves
 * the disclosure works in a real browser.
 */
async function openFilters(page: Page) {
  await page.getByRole('button', { name: 'Show filters' }).click();
  await expect(page.getByLabel(/date scope/i)).toBeVisible();
}

/**
 * Resolved `body` background, read from the real computed style.
 *
 * `body` paints inside the webview, so an opaque body background hides the
 * transparent Tauri window. This is Chromium evidence that the wash is gated,
 * not evidence that OS desktop vibrancy or blur works: the desktop console is
 * locked and no native window is rendered here.
 */
async function canvasBackgrounds(page: Page): Promise<{ html: string; body: string }> {
  // The callback runs in the browser; the DOM lib is not in this project's tsconfig.
  return page.evaluate(() => {
    const view = globalThis as unknown as {
      getComputedStyle(node: unknown): { backgroundColor: string };
      document: { documentElement: unknown; body: unknown };
    };
    return {
      html: view.getComputedStyle(view.document.documentElement).backgroundColor,
      body: view.getComputedStyle(view.document.body).backgroundColor,
    };
  });
}

/**
 * Representative smoke run: the panel boots in a plain browser, says that it is
 * showing synthetic data, searches, narrows with a kind token, previews, and
 * dismisses. A screenshot is written to .local/ for visual inspection.
 */
test('panel searches, narrows, previews and dismisses', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(message.text());
  });

  await page.goto('/');

  await expect(page.getByText(/synthetic fixture preview/i)).toBeVisible();

  const field = page.getByRole('combobox', { name: /search your library/i });
  await field.click();
  await field.fill('bridge');

  const photos = page.getByRole('listbox', { name: 'Images' });
  await expect(photos).toBeVisible();
  await expect(photos.getByRole('option').first()).toBeVisible();
  // The count lives behind the filter row's nested disclosure, so open it rather
  // than dropping the assertion.
  await openFilters(page);
  await page.getByText('Count, status and shortcuts').click();
  await expect(page.getByText(/^\d+ matches$/)).toBeVisible();

  await page.screenshot({ path: '.local/e2e-results.png' });

  await field.fill('bridge type:ph');
  await field.press('Tab');
  await expect(field).toHaveValue('bridge type:photo');

  await field.click();
  await field.press('Alt+Space');
  const preview = page.getByRole('complementary', { name: /preview/i });
  await expect(preview).toBeVisible();
  await page.screenshot({ path: '.local/e2e-preview.png' });

  await field.press('Escape');
  await expect(preview).toBeHidden();

  await field.fill('');
  await field.press('Escape');
  await expect(page.getByRole('button', { name: /hefty search/i })).toBeVisible();

  expect(errors).toEqual([]);
});

/**
 * Dark appearance is the reference look, so it gets its own visual check rather
 * than being assumed from the tokens.
 */
/**
 * Regression slice for the round-1 repairs, driven through the real browser:
 * scope tokens, Escape layering, menu dismissal, and the metadata fallback for
 * a rejected preview URL.
 */
test('scope, escape layering and menu dismissal behave in the browser', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(message.text());
  });

  await page.goto('/');
  const field = page.getByRole('combobox', { name: /search your library/i });
  await field.click();

  // The date scope writes a token the parser accepts and keeps it in the field.
  await field.fill('bridge');
  await openFilters(page);
  await page.getByLabel(/date scope/i).selectOption('1');
  await expect(field).toHaveValue('bridge after:7d');
  await expect(page.getByRole('listbox', { name: 'Images' })).toBeVisible();

  // An unresolvable folder is refused, not searched loosely: no result rows may
  // remain and the scope control must be flagged.
  const folder = page.getByLabel(/folder scope/i);
  await expect(folder).toBeVisible();
  await field.fill('bridge in:NoSuchFolder');
  await expect(page.getByText(/no indexed folder matches/i)).toBeVisible();
  await expect(folder).toHaveAttribute('aria-invalid', 'true');
  await expect(page.getByRole('listbox', { name: 'Images' })).toBeHidden();
  await expect(page.getByText(/^\d+ matches$/)).toBeHidden();

  // Recovering the scope searches again.
  await field.fill('bridge');
  await expect(page.getByRole('listbox', { name: 'Images' })).toBeVisible();
  await expect(folder).not.toHaveAttribute('aria-invalid', 'true');

  // Escape closes the suggestion list without eating the query.
  await field.fill('/theme da');
  await expect(page.getByRole('listbox', { name: /suggestions/i })).toBeVisible();
  await field.press('Escape');
  await expect(page.getByRole('listbox', { name: /suggestions/i })).toBeHidden();
  await expect(field).toHaveValue('/theme da');
  await field.press('Escape');
  await expect(field).toHaveValue('');

  // The row menu closes on an outside click.
  await field.fill('bridge');
  await expect(page.getByRole('listbox', { name: 'Images' })).toBeVisible();
  await page.getByRole('button', { name: /^Actions for / }).first().click();
  await expect(page.getByRole('menu')).toBeVisible();
  await page.mouse.click(20, 20);
  await expect(page.getByRole('menu')).toBeHidden();

  // Tab leaves the grid instead of being trapped in it.
  await field.click();
  await field.press('ArrowDown');
  await expect(page.locator('[role="option"][tabindex="0"]')).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(page.locator('[role="option"][tabindex="0"]')).not.toBeFocused();

  await page.screenshot({ path: '.local/e2e-scopes.png' });
  expect(errors).toEqual([]);
});

/**
 * The reference's resting appearance, captured for visual inspection next to
 * docs/references/frontend/frames/f02.png. Not a pixel comparison: the
 * wallpaper behind the panel differs, so this proves component geometry and
 * chrome, not colour parity with the reference capture.
 */
test('captures the resting panel states for visual comparison', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(message.text());
  });

  await page.goto('/');

  const field = page.getByRole('combobox', { name: /search your library/i });
  await field.click();

  /*
   * The fixture adapter gets the review wash so a capture shows what the glass
   * is doing. Chromium proof only, not an OS vibrancy claim.
   */
  const fixtureWash = await canvasBackgrounds(page);
  expect(fixtureWash.body).toBe('rgb(61, 136, 189)');
  expect(fixtureWash.html).toBe('rgba(0, 0, 0, 0)');

  // Resting, no query: pill plus Backpack only.
  await expect(page.getByRole('search')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Indexing and folders' })).toBeHidden();
  await expect(page.getByRole('button', { name: 'Add folders' })).toBeHidden();
  await expect(page.getByRole('button', { name: 'Settings', exact: true })).toBeHidden();
  // No second collapsed bar under the Backpack button. The reference resting
  // state ends at the floating button.
  await expect(page.locator('.detail-disclosure')).toHaveCount(0);
  await expect(page.locator('[data-panel-chrome] > *:last-child')).toHaveClass(/panel-tail/);
  await page.screenshot({ path: '.local/ui-visual-round3/01-resting.png' });

  await field.fill('bridge');
  await expect(page.getByRole('listbox', { name: 'Images' })).toBeVisible();
  await page.screenshot({ path: '.local/ui-visual-round3/02-results.png' });

  /*
   * Geometry measured in the browser and compared with what was measured in
   * docs/references/frontend/frames/f02.png: pill 677x51 at full radius, sheet
   * 681 wide, 104px square thumbnails on an 8px gutter. The reference numbers
   * are from dark-edge detection on that frame; this asserts the app now draws
   * the same box sizes, not the same pixels.
   */
  const pill = (await page.getByRole('search').boundingBox())!;
  const sheet = (await page.locator('.panel').filter({ has: page.getByRole('listbox') }).boundingBox())!;
  const thumb = (await page.getByRole('listbox', { name: 'Images' }).locator('.thumb').first().boundingBox())!;
  /*
   * The reference pill's dark edges land on y 215 and y 266, which is 51px
   * between them or 52px counting both edges. The app is 52px border-box, which
   * is inside that one-pixel ambiguity rather than a fitted value.
   */
  expect(Math.round(pill.height)).toBeGreaterThanOrEqual(51);
  expect(Math.round(pill.height)).toBeLessThanOrEqual(52);
  expect(Math.round(sheet.width)).toBe(681);
  expect(Math.round(thumb.width)).toBe(104);
  expect(Math.round(thumb.height)).toBe(104);
  // Pill and sheet are left-aligned with each other, as in the reference.
  expect(Math.round(pill.x)).toBe(Math.round(sheet.x));

  // Filter row opened: the disclosure has to work, not just look collapsed.
  await openFilters(page);
  await page.screenshot({ path: '.local/ui-visual-round3/03-filters-open.png' });
  await page.getByRole('button', { name: 'Hide filters' }).click();

  /*
   * The reference sheet shows six thumbnails across. An empty query returns the
   * whole fixture library, so the strip's horizontal scroll and its advance
   * control are exercised rather than asserted away.
   */
  await field.fill('');
  const photos = page.getByRole('listbox', { name: 'Images' });
  const thumbs = photos.locator('.thumb');
  // Clearing searches the whole fixture library again, which is also the proof
  // the debounced re-query actually landed before anything is measured.
  await expect.poll(() => thumbs.count()).toBeGreaterThan(1);
  const first = (await thumbs.first().boundingBox())!;
  const second = (await thumbs.nth(1).boundingBox())!;
  // Horizontal strip on an 8px gutter, not a wrapped grid.
  expect(Math.round(first.y)).toBe(Math.round(second.y));
  expect(Math.round(second.x - (first.x + first.width))).toBe(8);

  // Five fixture photos fit inside 681px, so the strip does not overflow at the
  // reference width. Narrowing the window is the honest way to prove the
  // advance control is real and the strip scrolls instead of wrapping.
  await page.setViewportSize({ width: 560, height: 900 });
  await expect(photos).toBeVisible();
  expect(await photos.evaluate((node) => node.scrollWidth > node.clientWidth)).toBe(true);
  const advance = page.getByRole('button', { name: /scroll images results right/i });
  await expect(advance).toBeVisible();
  await advance.click();
  await expect.poll(() => photos.evaluate((node) => node.scrollLeft)).toBeGreaterThan(0);
  await page.screenshot({ path: '.local/ui-visual-round3/06-strip-scrolled.png' });
  await page.setViewportSize({ width: 1440, height: 900 });

  // Empty result set, and the honest detail line behind its own disclosure.
  await field.fill('zzzqqqnothing');
  await expect(page.getByText('No Assets Found')).toBeVisible();
  await page.screenshot({ path: '.local/ui-visual-round3/04-empty.png' });

  // A refused scope: the alert has to be findable with the row collapsed.
  await field.fill('bridge in:NoSuchFolder');
  await expect(page.getByText(/no indexed folder matches/i)).toBeVisible();
  await expect(page.getByLabel(/folder scope/i)).toBeHidden();
  await page.screenshot({ path: '.local/ui-visual-round3/05-scope-refusal.png' });

  /*
   * The controls come back with the disclosure, and the refusal stays readable
   * while they are hidden.
   */
  await openFilters(page);
  await expect(page.getByRole('button', { name: /indexing and folders/i })).toBeVisible();
  await expect(page.getByRole('button', { name: /add folders/i })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Settings', exact: true })).toBeVisible();
  await page.screenshot({ path: '.local/ui-visual-round3/07-filters-open-with-refusal.png' });
  await page.getByRole('button', { name: 'Hide filters' }).click();

  /*
   * Without the fixture adapter the body must resolve to transparent, which is
   * what lets a transparent Tauri window actually show the desktop. Forced with
   * the fixture flag off, since the running dev server is the fixture adapter.
   * This is CSS evidence in Chromium; it is not proof of OS vibrancy.
   */
  await page.evaluate(() => {
    (globalThis as unknown as { document: { body: { classList: { remove(name: string): void } } } })
      .document.body.classList.remove('is-fixture');
  });
  // Both levels. `body` transparent alone still leaves the UA white `html`
  // canvas painting over the desktop, which the first capture proved.
  const nativeMode = await canvasBackgrounds(page);
  expect(nativeMode.body).toBe('rgba(0, 0, 0, 0)');
  expect(nativeMode.html).toBe('rgba(0, 0, 0, 0)');
  /*
   * `omitBackground` drops Playwright's own white matte. Without it the capture
   * looks identical to a white-painted panel no matter what the page does, so
   * this PNG has a transparent background and a checkerboard host when viewed.
   */
  await page.screenshot({
    path: '.local/ui-visual-round3/08-native-mode-transparent.png',
    omitBackground: true,
  });

  expect(errors).toEqual([]);
});

test('renders the dark glass panel', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'dark' });
  await page.goto('/');

  const field = page.getByRole('combobox', { name: /search your library/i });
  await field.click();
  await field.fill('harbour water');

  await expect(page.getByRole('listbox', { name: 'Images' })).toBeVisible();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await page.screenshot({ path: '.local/e2e-dark.png' });
});

/**
 * The two sheets and the empty state are the surfaces a user hits when
 * something is not ready, so they get inspected rather than assumed.
 */
test('shows the indexing sheet, settings and an honest empty state', async ({ page }) => {
  await page.goto('/');

  const field = page.getByRole('combobox', { name: /search your library/i });
  await field.click();
  await field.fill('nothingmatchesthis');

  await expect(page.getByText('No Assets Found')).toBeVisible();
  await page.screenshot({ path: '.local/e2e-empty.png' });

  await field.fill('');
  // Clearing the field brings the whole indexed library back, which is also the
  // proof that an empty query really searches instead of short circuiting.
  await expect(page.getByRole('listbox', { name: 'Images' })).toBeVisible();

  // Both surfaces live in the collapsed filter row, which closes on selection so
  // the sheet cannot land on the button that opened it.
  await openFilters(page);
  await page.getByRole('button', { name: /indexing and folders/i }).click();
  await expect(page.getByRole('region', { name: /indexing/i })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Show filters' })).toBeVisible();
  await page.screenshot({ path: '.local/e2e-indexing.png' });

  await openFilters(page);
  await page.getByRole('button', { name: /^settings$/i }).click();
  const settings = page.getByRole('region', { name: /settings/i });
  await expect(settings).toBeVisible();
  await expect(settings.getByRole('switch', { name: /people search/i })).toBeDisabled();
  await page.screenshot({ path: '.local/e2e-settings.png' });
});