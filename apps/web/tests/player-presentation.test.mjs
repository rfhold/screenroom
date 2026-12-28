import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { compile } from 'svelte/compiler';
import { chromium } from '@playwright/test';

const require = createRequire(import.meta.url);
const { build } = createRequire(require.resolve('vite'))('esbuild');
const root = fileURLToPath(new URL('..', import.meta.url));
const previews = process.env.SCREENROOM_PLAYER_PREVIEW_DIR;

test('isolated player keeps geometry, dismisses menus and hides idle controls after Play', { timeout: 60_000 }, async () => {
  const theme = await readFile(`${root}/src/lib/theme.css`, 'utf8');
  const result = await build({
    stdin: {
      contents: `import { mount } from 'svelte'; import Screen from './src/lib/components/PlaybackScreen.svelte';
        window.starts = [];
        window.events = [];
        window.screenPlayer = mount(Screen, { target: document.body, props: { itemId:'isolated', title:'A very long title '.repeat(30), context:{source_id:'source',library_id:'library'},
          hint:{kind:'Episode',progress:50,runtimeSeconds:600}, onNext: next => window.starts.push(next.id), onClose:()=>window.closedPlayer=true } });`,
      resolveDir: root,
    },
    bundle: true, write: false, format: 'iife', platform: 'browser', conditions: ['browser'],
    define: {
      'import.meta.env.VITE_SCREENROOM_SAME_ORIGIN': '""',
      'import.meta.env.VITE_SCREENROOM_API_ENDPOINT': '""',
    },
    plugins: [{ name: 'isolated-player', setup(build) {
      build.onResolve({ filter: /\/core\/client$/ }, () => ({ path: 'client', namespace: 'fixture' }));
      build.onResolve({ filter: /\/core\/playback$/ }, () => ({ path: 'playback', namespace: 'fixture' }));
      build.onLoad({ filter: /.*/, namespace: 'fixture' }, ({ path }) => ({ contents: path === 'client'
        ? `export const records={clear(){}}; export const client=async()=>({invalidate_reads(){}}); export const newClient=async()=>({
          free(){}, cancel_all(){}, async next_episode(id, scope){
            window.prefetch=[id, scope];
            if (location.search==='?last') return null;
            if (location.search==='?slow') await new Promise(resolve=>window.resolveNext=resolve);
            return {id:'second',title:'New season',subtitle:'S02E01'};
          }});`
        : `export const seconds=value=>Number(value)/1000; export const mediaURL=()=> 'isolated-media';
          export class Playback {
            busy=true; closed=false; blocked=false; session=null; status='Preparing player'; started=false;
            constructor(client,media,view){this.media=media;this.view=view;window.owner=this;}
            create(){ window.readyPlayer=()=>{
              this.busy=false;
              this.session={session_id:'session',transport:{timeline_offset_ms:'10000',duration_ms:'600000'},tracks:[
                {id:'audio',kind:'audio',display_name:'A very long audio track '.repeat(20),available:true,selected:true},
                {id:'sub',kind:'subtitle',display_name:'English',available:true,selected:true,subtitle_mode:'webvtt'}]};
              this.view();const video=document.querySelector('video');video.dispatchEvent(new Event('loadeddata'));video.play();
            }; window.failPlayer=()=>{this.blocked=true;this.status='unknown';this.view()}; }
            event(kind){window.events.push(kind)} progress(){window.events.push('progress')} update(value){window.trackUpdate=value}
            exit(reason, end){if(!this.closed)window.stop=[reason,end];this.closed=true} settled(){return Promise.resolve()}
          }` }));
      build.onLoad({ filter: /\.svelte$/ }, async ({ path }) => ({
        contents: compile(await readFile(path, 'utf8'), { filename: path, generate: 'client', css: 'injected' }).js.code,
        resolveDir: path.slice(0, path.lastIndexOf('/')),
      }));
    } }],
  });
  const browser = await chromium.launch({ headless: true });
  try {
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, hasTouch: true });
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.clock.install();
    await page.addInitScript(() => {
      let paused = true;
      Object.defineProperties(HTMLMediaElement.prototype, {
        paused: { get: () => paused },
        duration: { get: () => 590 },
        readyState: { get: () => 4 },
      });
      const attribute = HTMLMediaElement.prototype.getAttribute;
      HTMLMediaElement.prototype.getAttribute = function(name) { return name === 'src' ? 'isolated-media' : attribute.call(this, name); };
      HTMLMediaElement.prototype.play = function() { paused = false; this.dispatchEvent(new Event('play')); this.dispatchEvent(new Event('playing')); return Promise.resolve(); };
      HTMLMediaElement.prototype.pause = function() { paused = true; this.dispatchEvent(new Event('pause')); };
      HTMLMediaElement.prototype.load = function() {};
    });
    await page.route('http://player.test/**', route => route.fulfill(route.request().url().endsWith('/app.js')
      ? { contentType: 'text/javascript', body: result.outputFiles[0].text }
      : { contentType: 'text/html', body: `<!doctype html><html><head><style>${theme}</style></head><body><script src="/app.js"></script></body></html>` }));
    await page.goto('http://player.test/');
    assert.deepEqual(errors, []);
    const video = page.locator('video');
    const dots = page.locator('[role=status] .sweep');
    await dots.waitFor();
    assert.equal(await page.locator('.elapsed').innerText(), '5:00');
    assert.deepEqual(await page.evaluate(() => window.prefetch), ['isolated', {source_id:'source', library_id:'library'}]);
    assert.equal(await page.locator('.state .sr-only').textContent(), 'Loading video');
    assert.equal(await page.locator('.state h2, .state svg').count(), 0);
    const geometry = await video.boundingBox();
    await video.evaluate(node => { window.originalVideo = node; });
    await page.clock.runFor(4000);
    assert.equal(await page.locator('header').evaluate(node => node.inert), false);
    await page.evaluate(() => window.readyPlayer());
    await video.dispatchEvent('waiting');
    await dots.waitFor();
    assert.equal(await page.locator('.state .sr-only').textContent(), 'Buffering');
    await video.dispatchEvent('playing');
    assert.equal(await page.locator('.transport .play path').count(), 1);
    assert.deepEqual(await video.boundingBox(), geometry);
    if (previews) await page.screenshot({ path: `${previews}/player-polish-preview-desktop.png` });
    await page.mouse.move(700, 400);
    await page.clock.runFor(3200);
    assert.equal(await page.locator('.controls').evaluate(node => node.inert), true);
    assert.equal(await page.locator('header').evaluate(node => node.inert), true);
    assert.equal(await page.locator('section').evaluate(node => node === document.activeElement), true, 'entry autofocus transfers to the stable stage before hiding');
    for (const key of ['Shift', 'ArrowRight', 'x']) {
      await page.keyboard.press(key);
      assert.equal(await page.locator('.controls').evaluate(node => node.inert), false, `${key} reveals chrome`);
      assert.equal(await page.locator('section').evaluate(node => node === document.activeElement), true, `${key} leaves focus on the stage`);
      await page.clock.runFor(3200);
      assert.equal(await page.locator('.controls').evaluate(node => node.inert), true, `${key} on the stage must not latch chrome open`);
    }
    const select = () => page.evaluate(() => document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key: 'Select', bubbles: true, cancelable: true })));
    await page.keyboard.press('ArrowRight');
    await page.keyboard.press('ArrowRight');
    assert.equal(await page.getByRole('button', { name: 'Pause', exact: true }).evaluate(node => node === document.activeElement), true);
    await page.clock.runFor(3200);
    assert.equal(await page.locator('.controls').evaluate(node => node.inert), true, 'remote arrow focus expires');
    assert.equal(await page.locator('section').evaluate(node => node === document.activeElement), true);
    await select();
    assert.equal(await video.evaluate(node => node.paused), false, 'Select only reveals hidden controls');
    await page.keyboard.press('ArrowRight');
    await page.keyboard.press('ArrowRight');
    await select();
    assert.equal(await video.evaluate(node => node.currentTime), 10);
    await page.clock.runFor(3200);
    assert.equal(await page.locator('.controls').evaluate(node => node.inert), true, 'remote Select focus expires');
    assert.equal(await page.locator('section').evaluate(node => node === document.activeElement), true);
    await page.keyboard.press('Tab');
    assert.equal(await page.locator('.controls').evaluate(node => node.inert), false);
    assert.equal(await page.getByRole('button', { name: 'Back to details' }).evaluate(node => node === document.activeElement), true);
    await page.clock.runFor(4000);
    assert.equal(await page.locator('.controls').evaluate(node => node.inert), false);
    await page.keyboard.press('Tab');
    await page.keyboard.press('ArrowLeft');
    assert.equal(await video.evaluate(node => node.currentTime), 0);
    await page.clock.runFor(4000);
    assert.equal(await page.getByRole('slider', { name: 'Playback position' }).evaluate(node => node === document.activeElement), true);
    await page.getByRole('button', { name: 'Mute', exact: true }).click();
    await page.clock.runFor(3200);
    assert.equal(await page.locator('.controls').evaluate(node => node.inert), true, 'pointer focus must not latch visible controls');
    assert.equal(await page.locator('section').evaluate(node => node === document.activeElement), true, 'hidden buttons cannot retain focus');
    await page.touchscreen.tap(700, 400);
    assert.equal(await page.locator('.controls').evaluate(node => node.inert), false);
    assert.equal(await video.evaluate(node => node.paused), false, 'a reveal tap must not accidentally toggle playback');
    await page.mouse.move(710, 400);
    await page.getByRole('button', { name: 'Playback settings', exact: true }).click();
    await page.clock.runFor(4000);
    assert.equal(await page.locator('.controls').evaluate(node => node.inert), false);
    assert.deepEqual(await video.boundingBox(), geometry);
    assert.equal(await video.evaluate(node => node === window.originalVideo), true);
    const sizing = page.getByRole('combobox', { name: 'Video size' });
    assert.equal(await sizing.inputValue(), 'fit');
    await sizing.selectOption('fill');
    assert.equal(await video.evaluate(node => getComputedStyle(node).objectFit), 'cover');
    for (const zoom of ['1.1', '1.2', '1.3', '1.4', '1.5']) {
      await sizing.selectOption(zoom);
      const box = await video.boundingBox();
      assert.ok(Math.abs(box.width - geometry.width * Number(zoom)) < 1);
      assert.ok(Math.abs(box.height - geometry.height * Number(zoom)) < 1);
      assert.ok(Math.abs(box.x + box.width / 2 - geometry.x - geometry.width / 2) < 1);
      assert.equal(await video.evaluate(node => getComputedStyle(node).objectFit), 'contain');
    }
    await sizing.selectOption('fit');
    assert.deepEqual(await video.boundingBox(), geometry);
    assert.equal(await video.evaluate(node => node === window.originalVideo && !node.paused), true);
    await page.keyboard.press('Escape');
    assert.equal(await page.locator('#player-settings').count(), 0);
    assert.equal(await page.getByRole('button', { name: 'Playback settings' }).evaluate(node => node === document.activeElement), true);
    assert.equal(await page.evaluate(() => !!window.closedPlayer), false);
    await page.getByRole('button', { name: 'Playback settings', exact: true }).click();
    await page.mouse.click(700, 400);
    assert.equal(await page.locator('#player-settings').count(), 0);
    await page.getByRole('button', { name: 'Back 10 seconds' }).click();
    assert.equal(await video.evaluate(node => node.currentTime), 0, 'seek clamps to transport offset');
    await page.getByRole('button', { name: 'Forward 10 seconds' }).click();
    assert.equal(await video.evaluate(node => node.currentTime), 10);
    await page.getByRole('button', { name: 'Pause', exact: true }).click();
    assert.equal(await page.locator('.transport .play circle').count(), 15);
    assert.equal(await page.locator('.transport .play circle[fill="#ff855f"]').count(), 1);
    await page.getByRole('button', { name: 'Subtitle tracks' }).click();
    await page.getByRole('button', { name: 'Off', exact: true }).click();
    assert.equal(await page.evaluate(() => window.trackUpdate.subtitles_off), true);
    await page.keyboard.press('Escape');
    assert.equal(await page.getByRole('button', { name: 'Subtitle tracks' }).evaluate(node => node === document.activeElement), true);
    await page.clock.runFor(4000);
    assert.equal(await page.locator('.controls').evaluate(node => node.inert), false);
    const play = page.getByRole('button', { name: 'Play', exact: true });
    async function delayedAttach(paused, operation) {
      await video.evaluate(async (node, { paused, operation }) => {
        Object.defineProperty(node, 'readyState', { value: 1, configurable: true });
        Object.defineProperty(node, 'src', { writable: true, configurable: true });
        const { media, session } = window.owner;
        media.detach();
        await media.attach({ ...session.transport, mime_type: 'video/mp4' }, session, { paused, position_ms: '40000' });
        window.screenPlayer.control('seek', 50000);
        window.screenPlayer.control('seek', 70000);
        window.screenPlayer.control(operation, 0);
      }, { paused, operation });
    }
    const state = () => video.evaluate(node => [node.paused, node.currentTime]);
    await delayedAttach(false, 'pause');
    await video.dispatchEvent('loadedmetadata');
    assert.deepEqual(await state(), [true, 60], 'attach honors pause and latest seek with timeline offset');
    await delayedAttach(true, 'resume');
    await video.dispatchEvent('loadedmetadata');
    assert.deepEqual(await state(), [false, 60], 'resume overrides a paused restore');
    assert.equal(await page.locator('button[aria-label="Pause"] svg path[d="M7 4v16M17 4v16"][stroke-width="4"]').count(), 1);
    for (const reason of ['hidden', 'replaced', 'expired']) {
      await delayedAttach(true, 'resume');
      if (reason === 'expired') await page.clock.runFor(16000);
      if (reason === 'hidden') await page.evaluate(() => {
        Object.defineProperty(document, 'hidden', { value: true, configurable: true });
        document.dispatchEvent(new Event('visibilitychange'));
        delete document.hidden;
      });
      if (reason === 'replaced') await page.evaluate(() => {
        window.owner.session = { ...window.owner.session, session_id: 'replacement' };
        window.owner.view();
      });
      await video.dispatchEvent('loadedmetadata');
      assert.deepEqual(await state(), [true, 30], `ignore ${reason} commands`);
    }
    await video.evaluate(async node => {
      Object.defineProperty(node, 'readyState', { value: 1, configurable: true });
      Object.defineProperty(node, 'src', { writable: true, configurable: true });
      const { media, session } = window.owner;
      media.detach();
      await media.attach({ ...session.transport, mime_type: 'video/mp4' }, session, { paused: true, position_ms: '40000' });
    });
    assert.equal(await play.isEnabled(), false);
    await video.dispatchEvent('loadedmetadata');
    assert.equal(await video.evaluate(node => node.paused), true);
    assert.equal(await play.isEnabled(), true, 'paused track changes allow Play with metadata alone');
    assert.equal(await page.getByRole('slider', { name: 'Playback position' }).isEnabled(), false);
    assert.equal(await dots.count(), 0);
    await video.evaluate(node => {
      node.play = () => Promise.reject(new DOMException('Autoplay denied', 'NotAllowedError'));
    });
    await play.click();
    await video.dispatchEvent('durationchange');
    await page.getByText('Press Play to begin.').waitFor();
    assert.equal(await play.isEnabled(), true);
    await video.evaluate(node => { delete node.play; delete node.readyState; });
    await play.press('Enter');
    await page.clock.runFor(3200);
    assert.equal(await page.locator('.controls').evaluate(node => node.inert), true);
    await page.mouse.move(700, 400);
    const slider = await page.getByRole('slider', { name: 'Playback position' }).boundingBox();
    await page.mouse.move(slider.x + slider.width / 2, slider.y + slider.height / 2);
    await page.mouse.down();
    assert.equal(await video.evaluate(node => node.paused), true);
    assert.equal(await page.locator('.position .preview').innerText(), '5:05');
    await page.evaluate(() => window.events = []);
    await video.dispatchEvent('timeupdate');
    await video.dispatchEvent('seeked');
    assert.deepEqual(await page.evaluate(() => window.events), []);
    await page.clock.runFor(4000);
    assert.equal(await page.locator('.controls').evaluate(node => node.inert), false);
    await page.mouse.up();
    assert.equal(await video.evaluate(node => node.paused), false);
    const committed = await video.evaluate(node => node.currentTime);
    await page.keyboard.press('Enter');
    await page.keyboard.press('ArrowLeft');
    await page.clock.runFor(100);
    assert.equal(await video.evaluate(node => node.currentTime), committed - 10);
    await page.keyboard.press('Escape');
    assert.equal(await video.evaluate(node => node.currentTime), committed);
    await page.clock.runFor(3200);
    assert.equal(await page.locator('.controls').evaluate(node => node.inert), true);
    for (const size of [{ width: 320, height: 568 }, { width: 568, height: 280 }, { width: 1920, height: 1080 }]) {
      await page.setViewportSize(size);
      await page.mouse.move(100, 100);
      await page.getByRole('button', { name: 'Playback settings', exact: true }).click();
      const bounds = await video.boundingBox();
      assert.deepEqual(bounds, { x: 0, y: 0, ...size });
      const menu = await page.locator('#player-settings').boundingBox();
      assert.ok(menu.x >= 0 && menu.y >= 0 && menu.x + menu.width <= size.width && menu.y + menu.height <= size.height);
      assert.equal(await page.locator('dialog').evaluate(node => node.scrollWidth <= node.clientWidth), true);
      for (const button of await page.locator('.toolbar button').all()) {
        const box = await button.boundingBox();
        assert.ok(box.width >= 44 && box.height >= 44 && box.x >= 0 && box.x + box.width <= size.width);
      }
      await page.getByRole('combobox', { name: 'Subtitles' }).selectOption('');
      assert.equal(await page.evaluate(() => window.trackUpdate.subtitles_off), true);
      if (size.width === 320) {
        await page.getByRole('slider', { name: 'Volume', exact: true }).fill('0.4');
        assert.equal(await video.evaluate(node => node.volume), 0.4);
        if (previews) await page.screenshot({ path: `${previews}/player-polish-preview-mobile-menu.png` });
      }
      await page.keyboard.press('Escape');
      assert.deepEqual(await video.boundingBox(), bounds);
      if (previews && size.width === 320) await page.screenshot({ path: `${previews}/player-polish-preview-mobile.png` });
    }
    const beforeError = await video.boundingBox();
    await page.evaluate(() => window.failPlayer());
    await page.getByText('Playback stopped', { exact: true }).waitFor();
    await page.clock.runFor(4000);
    assert.equal(await page.locator('.controls').evaluate(node => node.inert), false);
    assert.deepEqual(await video.boundingBox(), beforeError);
    assert.equal(await video.evaluate(node => node === window.originalVideo), true);
    await page.keyboard.press('Escape');
    assert.equal(await page.evaluate(() => window.closedPlayer), true);
    for (const mode of ['play', 'cancel', 'background', 'slow', 'last', 'autoplay']) {
      await page.goto(`http://player.test/?${mode}`);
      await page.waitForFunction(() => !!window.readyPlayer && !!window.prefetch);
      await page.evaluate(() => window.readyPlayer());
      if (mode === 'play') await page.getByRole('slider', {name:'Playback position'}).press('End');
      else await video.dispatchEvent('ended');
      assert.deepEqual(await page.evaluate(() => window.stop), ['ended', 600]);
      if (mode === 'last') {
        assert.equal(await page.evaluate(() => window.closedPlayer), true);
        continue;
      }
      if (mode !== 'slow') await page.getByText('New season', { exact: true }).waitFor();
      if (mode === 'play') await page.getByRole('button', { name: 'Play now' }).click();
      if (mode === 'cancel' || mode === 'slow') await page.keyboard.press('Escape');
      if (mode === 'slow') await page.evaluate(() => window.resolveNext());
      if (mode === 'background') await page.evaluate(() => window.dispatchEvent(new Event('pagehide')));
      await page.clock.runFor(9000);
      if (mode !== 'play') assert.deepEqual(await page.evaluate(() => window.starts), []);
      await page.clock.runFor(2000);
      assert.deepEqual(await page.evaluate(() => window.starts), ['play', 'autoplay'].includes(mode) ? ['second'] : []);
    }
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
  }
});
