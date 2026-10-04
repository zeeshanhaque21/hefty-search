import { expect, test, type Page } from '@playwright/test';

async function assertFits(page: Page) {
  for (const selector of ['.pill', '.panel.has-preview, .panel:has(.panel-main)', '.panel-tail']) {
    const box = await page.locator(selector).boundingBox();
    expect(box, `${selector} has a rendered box`).not.toBeNull();
    expect(box!.x, `${selector} left`).toBeGreaterThanOrEqual(0);
    expect(box!.y, `${selector} top`).toBeGreaterThanOrEqual(0);
    expect(box!.x + box!.width, `${selector} right`).toBeLessThanOrEqual(720);
    expect(box!.y + box!.height, `${selector} bottom`).toBeLessThanOrEqual(460);
  }
}

test('panel remains usable at the configured native viewport', async ({ page }) => {
  await page.setViewportSize({ width: 720, height: 460 });
  await page.goto('/');
  const field = page.getByRole('combobox', { name: /search your library/i });
  await expect(field).toBeVisible();
  await page.screenshot({ path: '.local/native-layout/01-resting.png' });
  await assertFits(page);
  await field.fill('bridge');
  await expect(page.getByRole('listbox', { name: 'Images' })).toBeVisible();
  await page.screenshot({ path: '.local/native-layout/02-results.png' });
  await assertFits(page);
  await page.getByRole('button', { name: 'Show filters' }).click();
  await expect(page.getByLabel(/date scope/i)).toBeVisible();
  await page.screenshot({ path: '.local/native-layout/03-filters.png' });
  await assertFits(page);
});
