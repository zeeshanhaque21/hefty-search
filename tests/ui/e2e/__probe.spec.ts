
import { expect, test } from '@playwright/test';

test('probe geometry', async ({ page }) => {
  await page.setViewportSize({ width: 720, height: 460 });
  await page.goto('/');
  const field = page.getByRole('combobox', { name: /search your library/i });
  await field.fill('bridge');
  await expect(page.getByRole('listbox', { name: 'Images' })).toBeVisible();
  await page.getByRole('button', { name: 'Show filters' }).click();
  await expect(page.getByLabel(/date scope/i)).toBeVisible();

  // hit test every filter control
  for (const sel of ['.chips .chip', 'select[aria-label="Folder scope"]', 'select[aria-label="Date scope"]', 'select[aria-label="Sort order"]']) {
    const n = page.locator(sel).first();
    const name = sel;
    let msg = name + ' ';
    try {
      const b = await n.boundingBox();
      const hit = b ? await page.evaluate(([x, y]) => {
        const el = document.elementFromPoint(Math.round(x), Math.round(y));
        return el ? el.tagName + '.' + (el.className||'-') : 'none';
      }, [b.x + b.width/2, b.y + b.height/2]) : 'nobox';
      msg += 'box=' + (b ? Math.round(b.y)+'..'+Math.round(b.y+b.height) : 'null') + ' hit=' + hit;
    } catch (e) { msg += 'ERR ' + String(e).slice(0,60); }
    console.log('HIT ' + msg);
  }

  // scroll results to reveal a complete thumb + label
  const info = await page.evaluate(() => {
    const body = document.querySelector('.panel-body') as HTMLElement;
    body.scrollTop = body.scrollHeight;
    const card = document.querySelector('.card-wrap') as HTMLElement;
    const thumb = document.querySelector('.group-row .thumb') as HTMLElement;
    const label = document.querySelector('.card-label') as HTMLElement;
    const v = 460;
    const inside = (r: DOMRect) => r.top >= 0 && r.bottom <= v;
    return JSON.stringify({
      scrolled: body.scrollTop,
      range: body.scrollHeight - body.clientHeight,
      thumbFullyVisible: inside(thumb.getBoundingClientRect()),
      thumbRect: thumb.getBoundingClientRect().top + '..' + thumb.getBoundingClientRect().bottom,
      labelRect: label.getBoundingClientRect().top + '..' + label.getBoundingClientRect().bottom,
      labelVisible: inside(label.getBoundingClientRect()),
      cardTop: card.getBoundingClientRect().top,
    });
  });
  console.log('PROBE scroll :: ' + info);

  // sheets reachable at this size
  await page.getByRole('button', { name: /indexing and folders/i }).click();
  await expect(page.getByRole('region', { name: /indexing/i })).toBeVisible();
  console.log('PROBE indexing-sheet :: visible');
  await page.keyboard.press('Escape');
  await expect(page.getByRole('region', { name: /indexing/i })).toBeHidden();
  console.log('PROBE indexing-escape :: hidden');
  await page.getByRole('button', { name: 'Show filters' }).click();
  await page.getByRole('button', { name: /^settings$/i }).click();
  await expect(page.getByRole('region', { name: /settings/i })).toBeVisible();
  console.log('PROBE settings-sheet :: visible');
  await page.keyboard.press('Escape');
  await expect(page.getByRole('region', { name: /settings/i })).toBeHidden();
  console.log('PROBE settings-escape :: hidden');
});
