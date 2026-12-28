import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';
import { chromium } from '@playwright/test';
import { chooseUser } from '../e2e/choose-user.mjs';

const fixture = `
import { writable } from 'svelte/store';
export const records = new Map();
export let libraries = [];
export let capabilities;
export const settingsWarning = writable('');
export const configure = (l, c) => { libraries = l; capabilities = c; };
export const scope = (library = 'all', source_id = '') => ({ library_id: library === 'all' ? '' : library, source_id });
export const failure = e => String(e?.message || e);
export const credit = x => x;
export const allCredits = async () => [];
export const acquireArtwork = () => ({ promise: Promise.resolve(null), release() {} });
let settings = { scope: {}, source: 'all', types: { movie: true, series: true, episode: true } };
export const loadSettings = async () => settings;
export const saveSettings = async change => { settings = { ...settings, ...change }; };
const title = (id, kind = 'Movie', parent) => ({ id, title: id, kind, parent, year: '2026', meta: '', overview: '', cast: [], crew: [], providers: [{ provider: 'IMDb', status: 'source_supplied', url: 'https://www.imdb.com/title/tt1234567/' }], colors: ['#123', '#456'], rights: { label: 'Test' } });
const catalog = [...Array.from({ length: 24 }, (_, i) => title('Movie-' + i)), title('Show', 'Series'), title('Season', 'Season', 'Show'), title('Episode', 'Episode', 'Season')];
if (window.longSeason) {
  catalog.at(-1).progress = 40;
  catalog.push(...Array.from({ length: 23 }, (_, i) => title('Extra-' + i, 'Episode', 'Season')));
}
export const item = value => {
  const mapped = 'progress_percent' in value ? { ...value, progress: value.progress_percent } : value;
  records.set(mapped.id, mapped);
  return mapped;
};
export const getItem = async (id, context) => {
  window.calls.push(['get', id, context]);
  if (window.slowRead || id === window.slowId) await new Promise(resolve => { window.releaseRead = resolve; });
  const record = catalog.find(x => x.id === id);
  return window.freshEpisode && id === 'Episode' ? item({ ...record, watched: true, progress_percent: 72 }) : record;
};
const api = {
 signIn: async ({ operation }) => operation === 'status'
   ? { mode: 'local', users: [{ id: 'viewer', display_name: 'Test viewer' }] }
   : { user_id: 'viewer', token: 'fixture' },
 withSession: () => api,
 manage: async () => ({ me: { id: 'viewer', name: 'Test viewer', admin: true }, device_id: 'browser', members: [], users: [], libraries: [] }),
 connect: async () => ({ devices: [], history: [] }),
 get_current_user: async () => ({ display_name: 'Test viewer' }),
 list_jellyfin_sources: async () => ({ sources: [], next_page_token: '' }),
 watch_plan: async (id, scope) => {
   window.calls.push(['plan', id, scope]);
   if (window.delayPlan) await new Promise(resolve => { window.releasePlan = resolve; });
   return { count: id === 'Season' ? 23 : 1, token: 'confirmed-plan' };
 },
 set_watched: async (id, scope, watched, token) => {
   window.calls.push(['set', id, scope, watched, token]);
   if (window.delaySet) await new Promise(resolve => { window.releaseSet = resolve; });
   catalog.find(x => x.id === 'Episode').watched = watched;
   return id === 'Season' ? { updated: 21, failed: 2 } : { updated: 1, failed: 0 };
 },
 next_episode: async () => null,
 list_libraries: async () => {
   if (window.holdLibraries) await new Promise(resolve => { window.releaseLibraries = resolve; });
   return { libraries: [{ id: 'opaque-library', title: 'My library' }], next_page_token: '' };
 },
 get_search_capabilities: async () => ({ sources: ['all'], types: ['Movie', 'Series', 'Episode'], methods: ['text', 'fuzzy', 'semantic'], maximum_query_length: 160 }),
 get_home: async context => {
   window.homeRequests ??= [];
   window.homeRequests.push(context);
   if (window.failHome) throw new Error('Unexpected Home request');
   return [...window.watching ? [{ id: 'continue-watching', title: 'Continue watching', items: catalog.slice(0, 14).map(x => ({ ...x, id: x.id + '-watching', progress: 40 })) }] : [], { title: 'Recent', items: catalog.slice(0, 3) }];
 },
 list_library_items: async (_context, page) => ({ items: catalog.slice(page.token ? 12 : 0, page.token ? 24 : 12), next_page_token: page.token ? '' : 'next' }),
 list_children: async (id, page) => {
   window.calls.push(['children', id, page.token]);
   const entries = catalog.filter(x => x.parent === id);
   if (!window.longSeason) return { items: entries, next_page_token: '' };
   const offset = Number(page.token);
   return { items: entries.slice(offset, offset + 8), next_page_token: offset + 8 < entries.length ? String(offset + 8) : '' };
 },
 search_people: async (query, page) => query === 'Morgan'
   ? { credits: [{ id: page.token ? 'second' : 'first', name: page.token ? 'Morgan Lee' : 'Morgan Jones' }], next_page_token: page.token ? '' : 'next' }
   : { credits: [], next_page_token: '' },
 list_person_titles: async (id, query, page, context) => {
   window.calls.push(['person', id, query, context]);
   return { items: catalog.slice(1, 2), next_page_token: '' };
 },
 search: async request => { window.calls.push(['search', request]); return { items: catalog.slice(request.page.token ? 12 : 0, request.page.token ? 24 : 12), next_page_token: request.page.token ? '' : 'next', effective_methods: { text: true } }; },
 create_playback_session: async request => { window.calls.push(['create', request]); throw new Error('Owned fixture unavailable'); },
 cancel_all() {}, invalidate_reads() {}, free() {}
};
export const client = async () => api;
export const changeSession = () => records.clear();
export const newClient = async () => api;
`;

async function serve(t) {
  const keys = ['SCREENROOM_WEB_OPERATOR_TARGET', 'SCREENROOM_WEB_OPERATOR_ORIGIN'];
  const environment = keys.map(key => [key, process.env[key]]);
  for (const key of keys) delete process.env[key];
  t.after(() => { for (const [key, value] of environment) { if (value === undefined) delete process.env[key]; else process.env[key] = value; } });
  const root = fileURLToPath(new URL('..', import.meta.url));
  const server = await createServer({
    root, server: { host: '127.0.0.1', port: 0, strictPort: false },
    plugins: [{ name: 'owned-navigation-fixture', enforce: 'pre', load(id) {
      if (id.endsWith('/src/lib/core/client.ts')) return fixture;
    } }],
  });
  await server.listen();
  t.after(() => server.close());
  return `http://127.0.0.1:${server.httpServer.address().port}`;
}

test('Home and title reads overlap library discovery; episode selection keeps the loaded season', async t => {
  const origin = await serve(t);
  const browser = await chromium.launch({ headless: true });
  t.after(() => browser.close());
  const page = await browser.newPage();
  await chooseUser(page, 'Test viewer');
  await page.addInitScript(() => {
    window.calls = [];
    window.holdLibraries = window.longSeason = true;
    window.IntersectionObserver = class { observe() {} disconnect() {} };
  });
  await page.goto(`${origin}/?source_id=source`);
  await page.waitForFunction(() => window.releaseLibraries && window.homeRequests?.length);
  assert.deepEqual(await page.evaluate(() => window.homeRequests), [{ library_id: '', source_id: 'source' }]);
  assert.equal(await page.locator('.poster-row').count(), 0);
  await page.evaluate(() => window.releaseLibraries());
  await page.locator('.poster-row').waitFor();
  await page.goto(`${origin}/titles/Season?library=opaque-library&source_id=source&series=Show`);
  await page.waitForFunction(() => window.releaseLibraries && window.calls.length === 2);
  await page.evaluate(() => { window.holdLibraries = false; window.releaseLibraries(); });
  const card = page.locator('.episodes .card').first();
  await card.waitFor();
  assert.equal(await card.locator('.watched').count(), 0);
  assert.match(await card.getAttribute('aria-label'), /Playback progress 40%/);
  assert.deepEqual(await page.evaluate(() => window.calls.filter(([kind]) => kind === 'get').map(call => call[1])), ['Show', 'Season']);
  await page.evaluate(() => { window.calls = []; window.slowId = 'Episode'; window.freshEpisode = true; });
  await card.click();
  await page.waitForFunction(() => window.releaseRead && window.calls.length === 3);
  assert.deepEqual(await page.evaluate(() => window.calls.map(call => call[1]).sort()), ['Episode', 'Season', 'Show']);
  await page.evaluate(() => window.releaseRead());
  await page.getByRole('heading', { name: 'Episode', exact: true }).waitFor();
  await card.locator('.watched').waitFor();
  assert.match(await card.getAttribute('aria-label'), /Playback progress 72%/);
  await page.locator('.episodes .card').nth(1).click();
  await page.getByRole('heading', { name: 'Extra-0', exact: true }).waitFor();
  assert.equal(await card.locator('.watched').count(), 1);
  assert.match(await card.getAttribute('aria-label'), /Playback progress 72%/);
  assert.equal(await page.evaluate(() => window.calls.some(([kind]) => kind === 'children')), false);
});

test('legacy browse routes skip Home even when its read would fail', async t => {
  const origin = await serve(t);
  const browser = await chromium.launch({ headless: true });
  t.after(() => browser.close());
  const page = await browser.newPage();
  await chooseUser(page, 'Test viewer');
  await page.addInitScript(() => { window.calls = []; window.homeRequests = []; window.failHome = true; });
  for (const [query, name] of [['?screen=browse&library=opaque-library&title=Movie-0', 'Movie-0'], ['?screen=browse&kind=Movie', 'Movies']]) {
    await page.goto(`${origin}/${query}`);
    await page.getByRole('heading', { name, exact: true }).waitFor();
    assert.deepEqual(await page.evaluate(() => window.homeRequests), []);
  }
});

test('direct episode, scoped Jellyfin confirmation, partial refresh and stale plan rejection', { timeout: 45_000 }, async t => {
  const origin = await serve(t);
  const browser = await chromium.launch({ headless: true });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 390, height: 700 } });
  await chooseUser(page, 'Test viewer');
  await page.addInitScript(() => { window.calls = []; });
  await page.goto(`${origin}/titles/Episode?library=opaque-library&source_id=source`);
  const selected = page.locator('.episodes .card[aria-current=page]');
  const detail = page.locator('.episode-detail');
  const bulk = page.getByRole('button', { name: 'Mark all watched' });
  await selected.waitFor();
  await page.locator('.episode-detail [data-action=play]:focus').waitFor();
  assert.equal(await page.locator('main article.detail').count(), 1);
  assert.equal(await page.locator('.episodes article').count(), 0);
  assert.equal(await bulk.count(), 0);
  await page.getByRole('link', { name: /Season overview/ }).click();
  await bulk.waitFor();
  assert.equal(await detail.count(), 0);
  let prompt;
  page.once('dialog', async dialog => { prompt = dialog.message(); await dialog.dismiss(); });
  await bulk.click();
  assert.match(prompt, /23 episodes.*reset playback progress/);
  assert.equal(await page.evaluate(() => window.calls.some(([name]) => name === 'set')), false);
  page.once('dialog', dialog => dialog.accept());
  await bulk.click();
  await page.getByText(/Updated 21 of 23. 2 failed/).waitFor();
  await page.locator('.episodes .card .watched').waitFor();
  await page.locator('.episodes .card').click();
  await selected.waitFor();
  const scope = { library_id: 'opaque-library', source_id: 'source' };
  assert.deepEqual(await page.evaluate(() => window.calls.find(([name]) => name === 'set')), ['set', 'Season', scope, true, 'confirmed-plan']);
  await detail.getByRole('button', { name: 'Mark unwatched' }).click();
  await selected.locator('.watch-dot:not(.watched)').waitFor();
  assert.deepEqual(await page.evaluate(() => window.calls.filter(([name]) => name === 'set').at(-1)), ['set', 'Episode', scope, false, 'confirmed-plan']);
  const play = detail.getByRole('button', { name: 'Play', exact: true });
  await play.focus();
  const before = await page.evaluate(() => scrollY);
  await play.press('Enter');
  await page.getByRole('dialog').waitFor();
  await page.keyboard.press('Escape');
  await page.locator('.episode-detail [data-action=play]:focus').waitFor();
  assert.equal(await page.evaluate(() => scrollY), before);
  await page.evaluate(() => { window.delayPlan = true; });
  await detail.getByRole('button', { name: 'Mark watched' }).click();
  await page.waitForFunction(() => !!window.releasePlan);
  await page.getByRole('navigation', { name: 'Breadcrumb' }).getByRole('link', { name: 'Season' }).click();
  await detail.waitFor({ state: 'detached' });
  await page.evaluate(() => window.releasePlan());
  assert.equal(await page.evaluate(() => window.calls.filter(([name]) => name === 'set').length), 2);
});

test('season depth survives an early selection, watched refresh, playback and Back', { timeout: 45_000 }, async t => {
  const origin = await serve(t);
  const browser = await chromium.launch({ headless: true });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 390, height: 700 }, reducedMotion: 'reduce' });
  await chooseUser(page, 'Test viewer');
  await page.addInitScript(() => {
    window.calls = [];
    window.longSeason = window.delaySet = true;
    window.IntersectionObserver = class { observe() {} disconnect() {} };
  });
  await page.goto(`${origin}/titles/Season?library=opaque-library&source_id=source`);
  const more = page.getByRole('button', { name: 'Load more', exact: true });
  await more.click();
  await more.click();
  const last = page.locator('.episodes .card').nth(23);
  await last.waitFor();
  page.once('dialog', dialog => dialog.accept());
  await page.getByRole('button', { name: 'Mark all watched' }).click();
  await page.waitForFunction(() => !!window.releaseSet);
  const deepScroll = () => page.evaluate(() => { scrollTo(0, document.body.scrollHeight - innerHeight - 200); return scrollY; });
  const seasonY = await deepScroll();
  await page.locator('.episodes .card').first().evaluate(el => el.click());
  const resume = page.locator('.episode-detail [data-action=play]');
  const startOver = page.locator('.episode-detail [data-action=beginning]');
  await resume.waitFor();
  assert.equal(await page.locator('.episodes .card').count(), 24);
  assert.equal(await page.getByRole('button', { name: 'Mark all watched' }).count(), 0);
  for (const button of [resume, startOver]) {
    assert.equal(await button.isDisabled(), true);
    await button.evaluate(el => el.click());
  }
  assert.equal(await page.evaluate(() => window.calls.some(([kind]) => kind === 'create')), false);
  await page.evaluate(() => window.releaseSet());
  await page.getByText(/Updated 21 of 23. 2 failed/).waitFor();
  await page.locator('.episodes .card[aria-current=page] .watched').waitFor();
  assert.equal(await resume.isEnabled(), true);
  assert.equal(await startOver.isEnabled(), true);
  await last.waitFor();
  const episodeY = await deepScroll();
  await resume.evaluate(el => { el.focus({ preventScroll: true }); el.click(); });
  await page.getByRole('dialog').waitFor();
  await page.evaluate(() => { window.calls = []; });
  await page.keyboard.press('Escape');
  await page.locator('.episode-detail [data-action=play]:focus').waitFor();
  await page.getByText(/Updated 21 of 23. 2 failed/).waitFor();
  assert.equal(await page.evaluate(() => scrollY), episodeY);
  await page.goBack();
  await resume.waitFor({ state: 'detached' });
  await last.waitFor();
  assert.equal(await page.evaluate(() => scrollY), seasonY);
  assert.deepEqual(await page.evaluate(() => window.calls.filter(([kind]) => kind === 'children').map(call => call[2])), ['', '8', '16', '', '8', '16']);
});

test('rapid sibling switches retain the grid and focus, reject stale details and collapse with one Back', { timeout: 45_000 }, async t => {
  const origin = await serve(t);
  const browser = await chromium.launch({ headless: true });
  t.after(() => browser.close());
  const page = await browser.newPage({ reducedMotion: 'reduce' });
  await chooseUser(page, 'Test viewer');
  await page.addInitScript(() => {
    window.calls = [];
    window.longSeason = true;
    window.slowId = 'Extra-0';
  });
  await page.goto(`${origin}/titles/Season?library=opaque-library&source_id=source`);
  const cards = page.locator('.episodes .card');
  await cards.first().evaluate(el => { window.grid = el.parentElement; });
  await cards.first().press('Enter');
  await page.getByRole('heading', { name: 'Episode', exact: true }).waitFor();
  await cards.nth(1).press('Enter');
  await page.waitForFunction(() => !!window.releaseRead);
  await cards.nth(2).press('Enter');
  await page.getByRole('heading', { name: 'Extra-1', exact: true }).waitFor();
  await page.evaluate(() => window.releaseRead());
  assert.equal(await page.locator('.episodes').evaluate(el => el === window.grid), true);
  assert.equal(await page.locator('main article.detail').count(), 1);
  assert.equal(await page.locator('.episodes article').count(), 0);
  assert.equal(await cards.nth(2).evaluate(el => el === document.activeElement && el.getAttribute('aria-current') === 'page'), true);
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: 'Mark all watched' }).waitFor();
  assert.equal(await page.locator('.episodes .card[aria-current]').count(), 0);
  assert.equal(await cards.first().evaluate(el => el === document.activeElement), true);
});

test('last people page hands focus to the new portrait and filters by ID', { timeout: 45_000 }, async t => {
  const origin = await serve(t);
  const browser = await chromium.launch({ headless: true });
  t.after(() => browser.close());
  const page = await browser.newPage();
  await chooseUser(page, 'Test viewer');
  await page.addInitScript(() => {
    window.calls = [];
    window.IntersectionObserver = class { observe() {} unobserve() {} disconnect() {} };
  });
  await page.goto(`${origin}/search?q=Morgan&mode=People&library=opaque-library&source_id=source`);
  await page.getByRole('button', { name: 'Load more people' }).press('Enter');
  await page.waitForFunction(() => document.activeElement?.textContent.includes('Morgan Lee'));
  await page.keyboard.press('Enter');
  await page.getByRole('button', { name: 'Remove Morgan Lee filter' }).waitFor();
  await page.locator('main .card').first().waitFor();
  assert.deepEqual(await page.evaluate(() => window.calls.find(x => x[0] === 'person')),
    ['person', 'second', '', { source_id: 'source', library_id: 'opaque-library' }]);
});

for (const viewport of [{ width: 1440, height: 900 }, { width: 390, height: 844 }]) test(`native Kit routes, history snapshots and ephemeral playback ${viewport.width}`, { timeout: 90_000 }, async t => {
  const origin = await serve(t);
  const browser = await chromium.launch({ headless: true });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport });
  await chooseUser(page, 'Test viewer');
  await page.addInitScript(() => { window.calls = []; });
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  for (const legacy of ['/?library=all', '/?screen=home&library=all']) {
    await page.goto(origin + legacy);
    await page.waitForURL(origin + '/');
    await page.getByRole('heading', { name: 'Home', exact: true }).waitFor();
    assert.equal(await page.getByText('Loading Screenroom…', { exact: true }).count(), 0);
  }
  const searchLink = page.getByRole('link', { name: 'Search', exact: true });
  const query = page.getByRole('searchbox');
  await searchLink.press('Enter');
  await page.locator('input[type=search]:focus').waitFor();
  await page.keyboard.type('movie');
  await page.locator('main .card').first().waitFor();
  await page.keyboard.press('ArrowLeft');
  assert.equal(await query.evaluate(input => input.selectionStart), 4);
  await page.keyboard.press('ArrowDown');
  assert.equal(await page.getByRole('button', { name: 'All', exact: true }).evaluate(button => button === document.activeElement), true);
  await page.keyboard.press('ArrowUp');
  await page.locator('input[type=search]:focus').waitFor();
  await page.keyboard.press('Enter');
  assert.equal(await page.locator('main .card').first().evaluate(card => card === document.activeElement), true);
  await searchLink.click();
  await page.locator('input[type=search]:focus').waitFor();
  await page.waitForFunction(() => document.querySelector('input[type=search]')?.value === '');
  await page.goto(`${origin}/?screen=browse&library=opaque-library&title=Movie-0&source_id=source`);
  await page.getByRole('heading', { name: 'Movie-0', exact: true }).waitFor();
  assert.match(page.url(), /\/titles\/Movie-0\?/);
  assert.equal(await page.getByText('source_supplied').count(), 0);
  await page.getByRole('button', { name: 'Play', exact: true }).click();
  await page.waitForURL('**/play/Movie-0?**');
  await page.waitForFunction(() => window.calls.some(x => x[0] === 'create'));
  assert.equal(await page.evaluate(() => window.calls.filter(x => x[0] === 'create').length), 1);
  assert.deepEqual(await page.evaluate(() => window.calls.find(x => x[0] === 'create')[1].scope), { source_id: 'source', library_id: 'opaque-library' });
  await page.locator('dialog').evaluate(dialog => { const a = document.createElement('a'); a.href = location.href; a.textContent = 'Current route'; dialog.append(a); });
  await page.getByRole('link', { name: 'Current route' }).click();
  // Back would otherwise race the router, which still handles this click.
  await page.waitForTimeout(500);
  assert.equal(await page.getByRole('dialog').count(), 1);
  assert.equal(await page.evaluate(() => window.calls.filter(x => x[0] === 'create').length), 1);
  await page.evaluate(() => { window.slowRead = true; });
  await page.goBack();
  await page.waitForFunction(() => !!window.releaseRead);
  assert.equal(await page.getByRole('dialog').count(), 0);
  await page.evaluate(() => { window.slowRead = false; window.releaseRead(); });
  await page.getByRole('heading', { name: 'Movie-0', exact: true }).waitFor();
  await page.goForward();
  await page.getByRole('button', { name: 'Play', exact: true }).waitFor();
  assert.equal(await page.getByRole('dialog').count(), 0);
  assert.equal(await page.evaluate(() => window.calls.filter(x => x[0] === 'create').length), 1);
  await page.reload();
  await page.getByRole('button', { name: 'Play', exact: true }).waitFor();
  assert.equal(await page.evaluate(() => window.calls.length && window.calls.filter(x => x[0] === 'create').length), 0);
  await page.goto(`${origin}/titles/Season?library=opaque-library&source_id=source`);
  await page.getByRole('link', { name: /Episode/ }).last().waitFor();
  await page.reload();
  await page.getByRole('link', { name: /Episode/ }).last().waitFor();
  await page.getByRole('link', { name: /Episode/ }).last().click();
  for (const reload of [false, true]) {
    if (reload) await page.reload();
    await page.getByRole('heading', { name: 'Episode', exact: true }).waitFor();
    const breadcrumb = page.getByRole('navigation', { name: 'Breadcrumb', exact: true });
    for (const name of ['Show', 'Season']) {
      const url = new URL(await breadcrumb.getByRole('link', { name, exact: true }).getAttribute('href'), origin);
      assert.equal(url.pathname, `/titles/${name}`);
      assert.equal(url.searchParams.get('library'), 'opaque-library');
      assert.equal(url.searchParams.get('source_id'), 'source');
    }
  }
  await page.goto(`${origin}/libraries/missing`);
  await page.getByRole('heading', { name: 'Not found', exact: true }).waitFor();
  await page.goto(`${origin}/search?q=Movie&library=opaque-library&source_id=source&types=Movie`);
  await page.getByText(/(?:12|24) loaded in My library/).waitFor();
  await page.getByRole('button', { name: 'Load more', exact: true }).evaluateAll(buttons => buttons[0]?.click());
  await page.getByText('24 loaded in My library').waitFor();
  const last = page.getByRole('link', { name: /Movie-23/ });
  await last.scrollIntoViewIfNeeded();
  await last.focus();
  const scroll = await page.evaluate(() => scrollY);
  await last.click();
  await page.getByRole('heading', { name: 'Movie-23', exact: true }).waitFor();
  await page.goBack();
  await page.getByText('24 loaded in My library').waitFor();
  t.diagnostic(`restored scroll ${await page.evaluate(() => scrollY)}; expected ${scroll}`);
  await page.waitForFunction(y => Math.abs(scrollY - y) < 2, scroll);
  assert.equal(await last.evaluate(link => link === document.activeElement), true);
  assert.match(page.url(), /source_id=source/);
  const searches = await page.evaluate(() => window.calls.filter(x => x[0] === 'search').length);
  await page.evaluate(async () => { const { revokePlayback } = await import('/src/lib/core/playback-lifecycle.ts'); revokePlayback(); });
  await last.click();
  await page.getByRole('heading', { name: 'Movie-23', exact: true }).waitFor();
  await page.waitForTimeout(500);
  await page.goBack();
  await page.waitForFunction(count => window.calls.filter(x => x[0] === 'search').length > count, searches);
  await page.getByRole('link', { name: 'Libraries', exact: true }).click();
  await page.getByText('Library management is unavailable on this connection.').waitFor();
  await page.reload();
  await page.getByText('Library management is unavailable on this connection.').waitFor();
  assert.deepEqual(errors, []);
});

for (const viewport of [{ width: 1280, height: 720 }, { width: 900, height: 700 }]) test(`arrow keys reach every control and never lose focus ${viewport.width}`, { timeout: 120_000 }, async t => {
  const origin = await serve(t);
  const browser = await chromium.launch({ headless: true });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport, reducedMotion: 'reduce' });
  await chooseUser(page, 'Test viewer');
  await page.addInitScript(() => { window.calls = []; window.watching = true; });
  await page.addInitScript(() => {
    const controls = 'a[href], button:enabled, input:enabled, select:enabled, summary, [tabindex="0"]';
    window.controls = () => [...document.querySelectorAll(controls)].filter(e => e.checkVisibility() && !e.closest('[data-scroll-buttons], .skip-link, details:not([open]) > :not(summary)'));
    window.focused = () => {
      const active = document.activeElement, box = active.getBoundingClientRect();
      const ring = [active, active.querySelector('.art')].some(e => e && getComputedStyle(e).outlineStyle !== 'none');
      return { index: window.controls().indexOf(active), shown: ring && box.bottom > 0 && box.top < innerHeight && box.right > 0 && box.left < innerWidth };
    };
  });
  const walk = async (name, start) => {
    await page.locator(start).first().waitFor();
    await page.keyboard.press('ArrowRight');
    const queue = [(await page.evaluate(() => window.focused())).index], edges = new Map();
    while (queue.length) {
      const from = queue.shift();
      if (edges.has(from)) continue;
      edges.set(from, []);
      for (const key of ['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight']) {
        await page.evaluate(index => { const e = window.controls()[index]; e.focus(); if (e.type === 'search') e.setSelectionRange(99, 99); e.scrollIntoView({ block: 'nearest', inline: 'nearest' }); }, from);
        await page.keyboard.press(key);
        const now = await page.evaluate(() => window.focused());
        assert.ok(now.index >= 0 && now.shown, `${name}: ${key} from control ${from} lost focus`);
        edges.get(from).push(now.index); queue.push(now.index);
      }
    }
    const missed = await page.evaluate(seen => window.controls().filter((_, index) => !seen.includes(index)).map(e => e.outerHTML.slice(0, 120)), [...edges.keys()]);
    assert.deepEqual(missed, [], `${name}: controls out of reach`);
    const home = new Set(await page.evaluate(() => window.controls().flatMap((e, index) => e.closest('aside') ? [index] : [])));
    for (let size = 0; size !== home.size;) { size = home.size; for (const [from, to] of edges) if (to.some(index => home.has(index))) home.add(from); }
    assert.deepEqual([...edges.keys()].filter(index => !home.has(index)), [], `${name}: controls that trap focus`);
  };
  await page.goto(origin); await walk('home', 'main .card');
  await page.goto(`${origin}/libraries`); await walk('libraries', '.library-list a');
  const everyTitle = () => page.waitForFunction(() => { scrollTo(0, document.body.scrollHeight); return document.querySelector('main a[href*="Movie-23"]'); });
  await page.goto(`${origin}/libraries/opaque-library`); await page.locator('main .card').first().waitFor(); await everyTitle(); await walk('library', 'main .card');
  for (const id of ['Show', 'Season', 'Movie-0']) {
    await page.goto(`${origin}/titles/${id}?library=opaque-library`); await walk(id, 'article.detail');
    assert.equal(await page.getByRole('button', { name: 'Play on…' }).count(), id === 'Movie-0' ? 1 : 0);
    assert.equal(await page.getByRole('link', { name: /View on IMDb/ }).count(), 1);
  }
  await page.goto(`${origin}/search`); await page.getByRole('searchbox').fill('movie'); await page.locator('main .card').first().waitFor(); await everyTitle(); await walk('search', 'main .card');
  await page.getByRole('button', { name: 'Search settings' }).press('Enter'); await walk('search settings', '#search-settings');

  // Mouse and wheel move the view, never the selection.
  await page.setViewportSize({ width: viewport.width, height: 480 });
  await page.goto(origin);
  const shelf = page.locator('.poster-row').first();
  await shelf.locator('.card').first().focus();
  const dimensions = await page.locator('.poster-row').evaluateAll(rows => rows.map(row => {
    const { width, height } = row.querySelector('.art').getBoundingClientRect();
    return [width, height, getComputedStyle(row).columnGap];
  }));
  assert.deepEqual(dimensions[0], dimensions[1]);
  assert.equal(await shelf.locator('.progress span').first().evaluate(node => node.style.width), '40%');
  const offset = () => shelf.evaluate(e => e.scrollLeft);
  await page.getByRole('button', { name: 'More titles in Continue watching' }).click();
  await page.waitForFunction(() => document.querySelector('.poster-row').scrollLeft > 100);
  const paged = await offset();
  await shelf.locator('.card').first().focus();
  await shelf.hover();
  await page.mouse.wheel(300, 0);
  await page.waitForFunction(() => document.querySelector('.poster-row').scrollLeft > 100);
  await page.mouse.wheel(0, 400);
  await page.waitForFunction(() => scrollY > 0);
  assert.equal(await shelf.locator('.card').first().evaluate(e => e === document.activeElement), true);
  assert.ok(paged > 100);
});
