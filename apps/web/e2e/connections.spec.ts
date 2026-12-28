import { expect, test, type Page } from '@playwright/test';
import { maintenanceServer, userId, type Options } from './maintenance-server';
import { chooseUser } from './choose-user.mjs';
test.beforeEach(async ({ page }) => chooseUser(page, 'Protocol user'));

type Server = Awaited<ReturnType<typeof maintenanceServer>>;
const fakeKey = 'synthetic-administrator-key-for-test-only';
const calls = (server: Server, rpc: string) => server.calls.filter(call => call.rpc === rpc);
const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true });
const key = (page: Page) => page.getByLabel('Administrator API key', { exact: true });
const profile = (page: Page) => page.getByRole('combobox', { name: 'Jellyfin profile', exact: true });
const library = (page: Page, name: string) => page.getByRole('checkbox', { name, exact: true });
async function enter(page: Page, origin: string) {
  await page.goto(`${origin}/maintenance`);
  await button(page, 'Add server').click();
  await page.getByLabel('Server URL', { exact: true }).fill('http://jellyfin.test:8096/base');
  await key(page).fill(fakeKey);
  await button(page, 'Connect').click();
}
async function select(page: Page) {
  await profile(page).selectOption('profile-one');
  await library(page, 'Library 1 movies').check();
}
const connected = (page: Page) => expect(page.getByRole('heading', { name: 'Test Jellyfin server', exact: true })).toBeVisible();
function scenario(name: string, options: Options, run: (page: Page, server: Server) => Promise<void>) {
  test(name, async ({ page }) => {
    const server = await maintenanceServer(true, { empty: true, ...options });
    try { await run(page, server); } finally { await server.close(); }
  });
}

for (const viewport of [{ width: 1440, height: 1000 }, { width: 360, height: 800 }]) scenario(`setup fits at ${viewport.width} pixels and forgets the key when closed`, {}, async (page, server) => {
  await page.setViewportSize(viewport);
  await enter(page, server.origin);
  await select(page);
  await expect(page.getByText('HTTP is not encrypted.', { exact: false })).toBeVisible();
  await expect(page.getByText('localhost means that container', { exact: false })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await expect(library(page, 'Music unsupported · unsupported')).toBeDisabled();
  await profile(page).selectOption('hidden-profile');
  await expect(button(page, 'Save')).toBeEnabled();
  await button(page, 'Cancel setup').click();
  await expect(button(page, 'Add server')).toBeFocused();
  await button(page, 'Add server').click();
  await expect(key(page)).toHaveValue('');
  expect(calls(server, 'SaveConnection')).toHaveLength(0);
});
scenario('saving makes one call that also starts the first sync, and keeps no key', {}, async (page, server) => {
  await enter(page, server.origin);
  await expect(profile(page)).toBeFocused();
  await select(page);
  await button(page, 'Save').click();
  await expect(page.getByText('Server added. Its first sync starts by itself.', { exact: true })).toBeVisible();
  await connected(page);
  await expect(button(page, 'Syncing')).toBeFocused();
  expect(calls(server, 'SaveConnection')).toHaveLength(1);
  expect(JSON.parse(calls(server, 'SaveConnection')[0].body)).toMatchObject({
    base_url: 'http://jellyfin.test:8096/base', api_key: fakeKey, server_id: 'test-server', profile_id: 'profile-one',
    library_ids: ['library-0'], local_user_id: userId, refresh: true,
  });
  expect(calls(server, 'RunSync')).toHaveLength(0);
  await button(page, 'Add server').click();
  await expect(key(page)).toHaveValue('');
  expect(await page.evaluate(() => JSON.stringify({ ...localStorage, ...sessionStorage }))).not.toContain(fakeKey);
  expect(page.url()).not.toContain(fakeKey);
});
scenario('an unconfirmed save is repeated only by hand, with the same body', { ambiguousSave: true }, async (page, server) => {
  await enter(page, server.origin);
  await select(page);
  await library(page, 'Library 2 television').check();
  await button(page, 'Save').click();
  await expect(button(page, 'Retry save')).toBeFocused();
  await button(page, 'Retry save').click();
  await connected(page);
  const saves = calls(server, 'SaveConnection');
  expect(saves).toHaveLength(2);
  expect(saves[0].body).toBe(saves[1].body);
  expect(JSON.parse(saves[0].body).library_ids).toEqual(['library-0', 'library-1']);
});
scenario('a reload after an unconfirmed save shows the server and does not save again', { ambiguousSave: true }, async (page, server) => {
  await enter(page, server.origin);
  await select(page);
  await button(page, 'Save').click();
  await expect(button(page, 'Retry save')).toBeVisible();
  await page.reload();
  await connected(page);
  expect(calls(server, 'SaveConnection')).toHaveLength(1);
  await expect(button(page, 'Retry save')).toHaveCount(0);
});
for (const code of ['credentials_rejected', 'invalid_server_identity', 'discovery_unavailable']) scenario(`connecting with ${code} is explained and cannot be saved`, { discoveryError: code }, async (page, server) => {
  await enter(page, server.origin);
  await expect(page.getByRole('alert')).toBeVisible();
  await expect(button(page, 'Connect')).toBeFocused();
  await expect(button(page, 'Save')).toHaveCount(0);
  expect(calls(server, 'SaveConnection')).toHaveLength(0);
});
for (const code of ['profile_unavailable', 'library_unavailable', 'server_identity_mismatch', 'unsupported_library_scope', 'selection_capacity']) scenario(`saving with ${code} is explained and offers no blind retry`, { saveError: code }, async (page, server) => {
  await enter(page, server.origin);
  await select(page);
  await button(page, 'Save').click();
  await expect(page.getByRole('alert')).toBeVisible();
  await expect(page.getByText(code)).toHaveCount(0);
  await expect(button(page, 'Retry save')).toHaveCount(0);
  expect(calls(server, 'SaveConnection')).toHaveLength(1);
});
scenario('selection limits apply before anything is sent', { manyLibraries: true }, async (page, server) => {
  await enter(page, server.origin);
  await profile(page).selectOption('profile-one');
  const every = page.getByRole('checkbox', { name: /^Library \d+ / });
  await expect(every).toHaveCount(33);
  for (const box of await every.all()) await box.check();
  await expect(button(page, 'Save')).toBeDisabled();
  await expect(page.getByText('Choose between 1 and 32 distinct libraries.', { exact: true })).toBeVisible();
  for (const box of (await every.all()).slice(1)) await box.uncheck();
  await library(page, 'Collections one collections').check();
  await library(page, 'Collections two collections').check();
  await expect(page.getByText('Choose at most one collections library.', { exact: true })).toBeVisible();
  await expect(button(page, 'Save')).toBeDisabled();
  expect(calls(server, 'SaveConnection')).toHaveLength(0);
});
scenario('changing the address or key discards what was found before', { delayedDiscovery: true }, async (page, server) => {
  await enter(page, server.origin);
  await expect.poll(() => calls(server, 'DiscoverConnection').length).toBe(1);
  await page.getByLabel('Server URL', { exact: true }).fill('https://new-server.test');
  server.releaseDiscovery();
  await expect(profile(page)).toHaveCount(0);
  await button(page, 'Connect').click();
  await expect.poll(() => calls(server, 'DiscoverConnection').length).toBe(2);
  server.releaseDiscovery();
  await expect(profile(page)).toBeVisible();
  await key(page).fill('changed-synthetic-key');
  await expect(button(page, 'Save')).toHaveCount(0);
});
for (const leave of ['cancel', 'navigate']) scenario(`${leave} during a save never repeats it and settles borrowed WASM`, { delayedSave: true }, async (page, server) => {
  const errors: string[] = [];
  page.on('pageerror', error => errors.push(error.message));
  page.on('console', message => { if (/Rust value|borrowed|unreachable|wasm.*free/i.test(message.text())) errors.push(message.text()); });
  await page.route('**/*', route => new URL(route.request().url()).origin === server.origin ? route.continue() : route.abort());
  await enter(page, server.origin);
  await select(page);
  await button(page, 'Save').evaluate(element => { for (let i = 0; i < 2; i++) element.dispatchEvent(new MouseEvent('click', { bubbles: true })); });
  await expect.poll(() => calls(server, 'SaveConnection').length).toBe(1);
  if (leave === 'cancel') await button(page, 'Cancel setup').click();
  await page.getByRole('link', { name: 'Home', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Libraries', exact: true })).toHaveCount(0);
  server.releaseSave();
  await page.goBack();
  await connected(page);
  await button(page, 'Add server').click();
  await expect(key(page)).toHaveValue('');
  expect(calls(server, 'SaveConnection')).toHaveLength(1);
  expect(errors).toEqual([]);
});
scenario('a missing local user is explained instead of invented', { missingUser: true }, async (page, server) => {
  await page.goto(`${server.origin}/?screen=maintenance`);
  await expect(page.getByRole('heading', { name: 'Create the first administrator' })).toBeVisible();
  await expect(button(page, 'Add server')).toHaveCount(0);
});
