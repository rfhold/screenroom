import { expect, test, type Page } from '@playwright/test';
import { maintenanceServer, runId, syncJob, syncLog, syncRun, type Options } from './maintenance-server';
import { isOperatorWrite } from './operator-wire';
import { chooseUser } from './choose-user.mjs';
test.beforeEach(async ({ page }) => chooseUser(page, 'Protocol user'));

type Server = Awaited<ReturnType<typeof maintenanceServer>>;
const count = (server: Server, rpc: string) => server.calls.filter(call => call.rpc === rpc).length;
const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true });
const run = (page: Page, index: number) => page.locator(`[data-run="${runId(index)}"]`);
const entries = (page: Page) => page.getByRole('region', { name: 'Log entries', exact: true }).getByRole('listitem');
function scenario(name: string, options: Options, body: (page: Page, server: Server) => Promise<void>, enabled = true) {
  test(name, async ({ page }) => {
    const server = await maintenanceServer(enabled, options);
    try { await body(page, server); } finally { await server.close(); }
  });
}
const open = (page: Page, server: Server) => page.goto(`${server.origin}/maintenance`);

for (const viewport of [{ width: 1280, height: 720 }, { width: 900, height: 700 }, { width: 360, height: 800 }]) scenario(`shows libraries, the job and its history at ${viewport.width} pixels, without writes`, {}, async (page, server) => {
  await page.setViewportSize(viewport);
  await open(page, server);
  await expect(page.getByRole('heading', { name: 'Test Jellyfin server', exact: true })).toBeVisible();
  await expect(page.getByText('Next sync: in 3 hours. Runs every 6 hours.', { exact: true })).toBeVisible();
  const movies = page.getByRole('listitem').filter({ hasText: 'Movies' });
  for (const text of ['11,204 movies', '10,980 posters saved', '131 missing']) await expect(movies).toContainText(text);
  await expect(page.locator('[data-run]')).toHaveCount(14);
  for (const [index, label] of ['Succeeded', 'Finished with problems', 'Succeeded', 'Failed', 'Succeeded', 'Cancelled'].entries()) await expect(run(page, index)).toHaveAccessibleName(new RegExp(`^${label}, `));
  await expect(page.getByText(/budget|polic|scope|candidate|capabilit|pause/i)).toHaveCount(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  expect(server.calls.filter(call => isOperatorWrite(call.rpc))).toHaveLength(0);
});
scenario('Sync now starts one sync, keeps focus and follows its progress', {}, async (page, server) => {
  await open(page, server);
  await button(page, 'Sync now').press('Enter');
  await expect(button(page, 'Syncing')).toBeFocused();
  await expect(page.getByText('Reading libraries', { exact: true })).toBeVisible();
  await button(page, 'Syncing').press('Enter');
  Object.assign(server.state.jobs[0].current!, { phase: 'artwork', done: 50, total: 200 });
  await expect(page.getByRole('progressbar', { name: 'Sync progress' })).toHaveAttribute('aria-valuenow', '25', { timeout: 8_000 });
  await expect(page.getByText('50 of 200', { exact: false })).toBeVisible();
  const finished = syncRun(98, 'succeeded', { started_at: new Date().toISOString(), finished_at: new Date().toISOString() });
  Object.assign(server.state.jobs[0], { state: 'waiting', current: null, history: [finished, ...server.state.jobs[0].history] });
  await expect(button(page, 'Sync now')).toBeFocused({ timeout: 8_000 });
  await expect(run(page, 98)).toHaveAccessibleName(/^Succeeded, /);
  expect(count(server, 'RunSync')).toBe(1);
});
scenario('a sync that cannot start says so and can be tried again', { runError: 'unavailable' }, async (page, server) => {
  await open(page, server);
  await button(page, 'Sync now').click();
  await expect(page.getByRole('alert')).toBeVisible();
  await expect(button(page, 'Sync now')).toBeFocused();
  expect(count(server, 'RunSync')).toBe(1);
});
scenario('polls every 3 seconds while running, every 30 otherwise, and not while hidden', { jobs: [syncJob({ state: 'running', current: syncRun(99, 'running') })] }, async (page, server) => {
  await page.clock.install();
  await open(page, server);
  await expect(button(page, 'Syncing')).toBeVisible();
  const reads = () => count(server, 'GetSync'), first = reads();
  await page.clock.runFor(3_100);
  await expect.poll(reads).toBe(first + 1);
  Object.assign(server.state.jobs[0], { state: 'waiting', current: null });
  await page.clock.runFor(3_100);
  await expect(button(page, 'Sync now')).toBeVisible();
  const idle = reads();
  await page.clock.runFor(29_000);
  expect(reads()).toBe(idle);
  await page.clock.runFor(1_500);
  await expect.poll(reads).toBe(idle + 1);
  const hide = (hidden: boolean) => page.evaluate(value => {
    Object.defineProperty(document, 'hidden', { configurable: true, value });
    document.dispatchEvent(new Event('visibilitychange'));
  }, hidden);
  await hide(true);
  const hiddenReads = reads();
  await page.clock.runFor(120_000);
  expect(reads()).toBe(hiddenReads);
  await hide(false);
  await expect.poll(reads).toBe(hiddenReads + 1);
});
scenario('the log opens for a chosen sync, filters errors and closes with Back', {}, async (page, server) => {
  await open(page, server);
  await run(page, 3).focus();
  await expect(page.getByText('Jellyfin stopped answering. Check that the server is running.', { exact: true })).toBeVisible();
  expect(count(server, 'ListSyncLog')).toBe(0);
  await page.keyboard.press('Enter');
  await expect(entries(page)).toHaveCount(6);
  expect(server.calls.find(call => call.rpc === 'ListSyncLog')!.runId).toBe(runId(3));
  await button(page, 'Errors only').click();
  await expect(entries(page)).toHaveCount(2);
  await expect(entries(page).first()).toContainText('The poster could not be downloaded.');
  await button(page, 'Everything').click();
  await expect(entries(page)).toHaveCount(24);
  await page.keyboard.press('Escape');
  await expect(entries(page)).toHaveCount(0);
  await expect(run(page, 3)).toBeFocused();
  await expect(page).toHaveURL(/\/maintenance$/);
});
scenario('older log entries load on request, and errors are looked for on later pages', { log: syncLog(450).map((entry, index) => index < 400 ? { ...entry, level: 'info' } : entry) }, async (page, server) => {
  await open(page, server);
  await run(page, 0).click();
  await expect(entries(page)).toHaveCount(200);
  await button(page, 'Older entries').click();
  await expect(entries(page)).toHaveCount(400);
  await button(page, 'Errors only').click();
  await expect(entries(page)).toHaveCount(4);
  await expect(button(page, 'Older entries')).toHaveCount(0);
  expect(count(server, 'ListSyncLog')).toBe(3);
});
scenario('a failed refresh keeps the last known state', {}, async (page, server) => {
  await page.clock.install();
  await open(page, server);
  await expect(button(page, 'Sync now')).toBeVisible();
  server.state.enabled = false;
  await page.clock.runFor(31_000);
  await expect(page.getByText(/^Could not refresh\. Showing the state at /)).toBeVisible();
  await expect(page.locator('[data-run]')).toHaveCount(14);
});
scenario('an unavailable server is explained and can be tried again', {}, async (page, server) => {
  await page.goto(`${server.origin}/?screen=maintenance`);
  await expect(page.getByRole('heading', { name: 'Libraries', exact: true })).toBeVisible();
  await expect(page.getByRole('alert')).toBeVisible();
  server.state.enabled = true;
  await button(page, 'Try again').click();
  await expect(button(page, 'Sync now')).toBeFocused();
}, false);
scenario('leaving during a read settles borrowed WASM', { delayedSync: true }, async (page, server) => {
  const errors: string[] = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.route('**/*', route => new URL(route.request().url()).origin === server.origin ? route.continue() : route.abort());
  await open(page, server);
  await expect.poll(() => count(server, 'GetSync')).toBe(1);
  await page.getByRole('link', { name: 'Home', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Libraries', exact: true })).toHaveCount(0);
  server.releaseSync();
  await page.goBack();
  await expect.poll(() => count(server, 'GetSync')).toBe(2);
  server.releaseSync();
  await expect(button(page, 'Sync now')).toBeVisible();
  expect(errors).toEqual([]);
});
scenario('arrow keys reach every control and Back leaves the page', {}, async (page, server) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto(server.origin);
  await page.getByRole('link', { name: 'Libraries', exact: true }).focus();
  await page.keyboard.press('Enter');
  await expect(button(page, 'Sync now')).toBeVisible();
  await page.keyboard.press('ArrowRight');
  await expect(page.locator('main :focus')).toHaveCount(1);
  const visited = new Set<string>();
  const step = async (key: string) => {
    await page.keyboard.press(key);
    await expect(page.locator(':focus')).toBeInViewport();
    visited.add(await page.evaluate(() => (document.activeElement as HTMLElement).dataset.run ?? document.activeElement!.getAttribute('aria-label') ?? document.activeElement!.textContent!.trim()));
  };
  for (const key of ['ArrowUp', 'ArrowUp', 'ArrowDown', 'ArrowDown', 'ArrowDown', 'ArrowDown', 'ArrowUp', ...Array<string>(15).fill('ArrowLeft'), 'ArrowRight', ...Array<string>(13).fill('ArrowRight')]) await step(key);
  for (const name of ['Add server', 'Sync now', 'Libraries on Test Jellyfin server', runId(0), runId(13)]) expect([...visited]).toContain(name);
  await page.keyboard.press('Escape');
  await expect(page).toHaveURL(`${server.origin}/`);
});
test('the production build reads and starts a sync over the shared endpoint', async ({ page }) => {
  test.setTimeout(120_000);
  const server = await maintenanceServer(true, { production: true });
  const urls: string[] = [];
  page.on('request', request => urls.push(request.url()));
  try {
    await open(page, server);
    await button(page, 'Sync now').click();
    await expect(button(page, 'Syncing')).toBeVisible();
    expect(count(server, 'RunSync')).toBe(1);
    expect(urls.some(url => url.includes('/_app/immutable/') && url.includes('.wasm'))).toBe(true);
    expect(urls).toContain(`${server.origin}/screenroom.operator.v1.OperatorService/RunSync`);
  } finally { await server.close(); }
});
