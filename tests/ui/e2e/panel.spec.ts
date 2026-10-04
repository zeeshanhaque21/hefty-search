import { expect, test } from '@playwright/test';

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

  const photos = page.getByRole('listbox', { name: 'Photos' });
  await expect(photos).toBeVisible();
  await expect(photos.getByRole('option').first()).toBeVisible();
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
test('renders the dark glass panel', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'dark' });
  await page.goto('/');

  const field = page.getByRole('combobox', { name: /search your library/i });
  await field.click();
  await field.fill('harbour water');

  await expect(page.getByRole('listbox', { name: 'Photos' })).toBeVisible();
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
  await expect(page.getByRole('listbox', { name: 'Photos' })).toBeVisible();

  await page.getByRole('button', { name: /indexing and folders/i }).click();
  await expect(page.getByRole('region', { name: /indexing/i })).toBeVisible();
  await page.screenshot({ path: '.local/e2e-indexing.png' });

  await page.getByRole('button', { name: /^settings$/i }).click();
  const settings = page.getByRole('region', { name: /settings/i });
  await expect(settings).toBeVisible();
  await expect(settings.getByRole('switch', { name: /people search/i })).toBeDisabled();
  await page.screenshot({ path: '.local/e2e-settings.png' });
});