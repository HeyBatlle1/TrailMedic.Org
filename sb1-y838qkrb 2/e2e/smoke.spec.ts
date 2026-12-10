import { expect, test, type Page } from '@playwright/test';

// One full scenario on a phone-sized screen, then the same app again with no network.

async function trailCount(page: Page): Promise<number> {
  const m = /What happened so far \((\d+)\)/.exec((await page.textContent('body')) ?? '');
  return m ? Number(m[1]) : 0;
}

test('bleeding scenario to completion, then works offline', async ({ page, context }) => {
  await page.goto('/');
  await page.locator('a[href="/triage/new"]').click();

  await page.getByTestId('conscious-yes').click();
  await page.getByTestId('breathing-yes').click();
  await page.getByTestId('bleeding-yes').click();
  await page.getByTestId('tag-injury:bleeding').click();
  await page.getByTestId('start').click();

  const complete = page.getByTestId('complete');
  const step = page.getByTestId('step');
  for (let i = 0; i < 300; i++) {
    await expect(complete.or(step)).toBeVisible();
    if (await complete.isVisible()) break;
    await expect(page.getByTestId('citations')).toBeVisible();
    const before = await trailCount(page);
    const kind = await step.getAttribute('data-kind');
    if (kind === 'question') await step.locator('[data-testid^="answer-"]').first().click();
    else if (kind === 'measure') await page.getByTestId('skip').click();
    else await page.getByTestId('done').click();
    await expect.poll(async () => (await complete.isVisible()) || (await trailCount(page)) > before).toBe(true);
  }
  await expect(complete).toBeVisible();

  // The service worker has cached the app, the wasm and the pack: reload with no network.
  await page.evaluate(() => navigator.serviceWorker.ready.then(() => undefined));
  await context.setOffline(true);
  await page.goto('/history');
  await expect(page.getByText('Completed')).toBeVisible();
  await page.goto('/triage/new');
  await expect(page.getByTestId('start')).toBeVisible();
});
