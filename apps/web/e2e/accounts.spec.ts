import { test, expect } from '@playwright/test';
import { maintenanceServer } from './maintenance-server';
import { bit, consumerWire, item, msg, nested, text, userId } from './public-consumer-wire';
import { encode } from 'uqr';

test('device QR contains only the public address and code; scans require approval and expire', async ({ page }) => {
  const server = await maintenanceServer();
  try {
    await page.clock.install();
    await page.setViewportSize({ width: 360, height: 740 });
    const address = `${server.origin}/signin`;
    const link = `${address}#pair=ABCD-1234`;
    let approvals = 0;
    await consumerWire(page, server.origin, call => {
      if (call.method !== 'SignIn') return;
      const action = nested(call, 1);
      const op = action.get(1)?.toString();
      if (op === 'status') return text(1, msg(text(1, 'local'), text(3, msg(text(1, userId), text(2, 'Viewer')))));
      if (op === 'pair') return text(1, msg(text(4, 'private'), text(5, 'ABCD-1234'), text(6, address), bit(10, 300)));
      if (op === 'approve') approvals++;
    });
    await page.goto(address);
    await page.getByRole('button', { name: 'Enter a device code' }).click();
    await page.getByLabel('Device code', { exact: true }).fill('abcd1234');
    await page.getByRole('button', { name: 'Continue' }).click();
    await expect(page.getByText(/Sign in to review device code ABCD-1234/)).toBeVisible();
    await expect(page).toHaveURL(address);
    await page.getByRole('button', { name: 'Cancel pairing' }).click();
    await page.getByRole('button', { name: 'Get a device code for this browser' }).click();
    const qr = page.getByLabel(/Scan to sign in/);
    await expect(qr).toBeVisible();
    const matrix = await qr.evaluate((node: HTMLCanvasElement) => {
      const context = node.getContext('2d')!;
      const modules = { length: node.width / 8 };
      return Array.from(modules, (_, y) => Array.from(modules, (_, x) =>
        context.getImageData(x * 8 + 4, y * 8 + 4, 1, 1).data[0] === 0));
    });
    expect(matrix).toEqual(encode(link, { border: 4, ecc: 'M' }).data);
    await page.getByRole('button', { name: 'Cancel' }).click();
    await page.goto(link);
    await expect(page.getByText(/Sign in to review/)).toBeVisible();
    await expect(page).toHaveURL(address);
    await page.getByRole('button', { name: 'Cancel pairing' }).click();
    await expect(page.getByText(/Sign in to review/)).toHaveCount(0);
    await page.goto(server.origin + '/settings');
    await page.goto(link);
    await expect(page.getByText(/Sign in to review/)).toBeVisible();
    await expect(page).toHaveURL(address);
    await page.getByRole('button', { name: 'Viewer' }).click();
    const code = page.getByLabel('Device code', { exact: true });
    await expect(code).toHaveValue('ABCD-1234');
    page.once('dialog', dialog => dialog.dismiss());
    await page.getByRole('dialog').getByRole('button', { name: 'Approve device' }).click();
    await page.keyboard.press('Escape');
    await expect(code).toHaveCount(0);
    await page.getByRole('button', { name: 'Enter a device code' }).click();
    await expect(code).toHaveValue('');
    await page.keyboard.press('Escape');
    await page.evaluate(url => {
      const anchor = document.createElement('a');
      anchor.href = url;
      document.body.append(anchor);
      anchor.click();
      anchor.remove();
    }, link);
    await expect(code).toHaveValue('ABCD-1234');
    await expect(page).toHaveURL(`${server.origin}/settings`);
    await page.clock.fastForward(301000);
    await expect(code).toHaveCount(0);
    expect(approvals).toBe(0);
  } finally { await server.close(); }
});

test('Play on lists controllable peers for this title and restores focus after sending', async ({ page }) => {
  const server = await maintenanceServer();
  try {
    const sent: string[] = [];
    await consumerWire(page, server.origin, call => {
      if (call.method === 'GetItem') return text(1, item('Film'));
      if (call.method !== 'Connect') return;
      const action = nested(call, 1);
      if (action.get(1)?.toString() === 'list') return text(1, msg(
        text(1, msg(text(1, 'abcdef-1'), text(2, 'TV'), bit(7))),
        text(1, msg(text(1, '123456-2'), text(2, 'TV'), bit(7))),
        text(1, msg(text(1, 'blocked'), text(2, 'Blocked'))),
        text(1, msg(text(1, 'browser'), text(2, 'Here'), bit(7)))));
      if (action.get(1)?.toString() === 'play') sent.push(`${action.get(2)}:${action.get(4)}`);
    });
    await page.goto(`${server.origin}/titles/Film?library=all`);
    const play = page.getByRole('button', { name: 'Play on…' });
    await play.click();
    const chooser = page.getByRole('dialog', { name: /Film/ });
    await expect(chooser).toBeVisible();
    await expect(chooser).not.toContainText(/Here|Blocked|Recent playback/);
    await expect(chooser.getByRole('button', { name: /TV · abcdef/ })).toBeVisible();
    await chooser.getByRole('button', { name: /TV · 123456/ }).click();
    await expect(chooser).toHaveCount(0);
    await expect(play).toBeFocused();
    expect(sent).toEqual(['123456-2:Film']);
  } finally { await server.close(); }
});

test('history and device permissions display only confirmed changes, including after refresh', async ({ page }) => {
  const server = await maintenanceServer();
  let release!: () => void;
  const refreshing = new Promise<void>(resolve => release = resolve);
  try {
    let accept = false, shared = false, waiting = false;
    await consumerWire(page, server.origin, async call => {
      if (!['Manage', 'Connect'].includes(call.method)) return;
      const op = nested(call, 1).get(1)?.toString();
      if (op === 'history' || op === 'allow') return false;
      if (call.method === 'Manage') return text(1, msg(
        text(1, msg(text(1, userId), text(2, 'Protocol user'), bit(5), text(6, 'house'))),
        text(2, 'House'), text(6, 'browser')
      ));
      if (op === 'share') {
        if (!accept) return false;
        shared = true;
      }
      if (op === 'list') {
        if (shared) { waiting = true; await refreshing; }
        return text(1, msg(
          text(1, msg(text(1, 'abcdef-1'), text(2, 'TV'), text(3, userId), bit(5, Number(shared)), bit(8), text(15, 'session'))),
          text(1, msg(text(1, '123456-2'), text(2, 'TV'), text(3, userId)))));
      }
    });
    await page.goto(`${server.origin}/settings`);
    const history = page.getByLabel('Use household profile');
    await history.click();
    await expect(page.getByRole('alert')).toContainText('Change unconfirmed');
    await expect(history).not.toBeChecked();
    await page.getByRole('button', { name: 'Refresh account' }).click();
    await expect(page.getByText('Account refreshed.')).toBeVisible();
    await expect(history).not.toBeChecked();
    await page.getByText('Devices and activity').click();
    const device = page.getByRole('group', { name: /TV · abcdef/ });
    await expect(page.getByRole('group', { name: /TV · 123456/ })).toBeVisible();
    const share = device.getByLabel('Shared household device');
    const allow = device.getByLabel('Allow household control');
    for (const control of [share, allow]) {
      await control.click();
      await expect(page.getByRole('dialog').getByRole('alert')).toContainText('Change unconfirmed');
      await expect(control).not.toBeChecked();
      await page.getByRole('button', { name: 'Refresh devices' }).click();
      await expect(control).toBeEnabled();
      await expect(control).not.toBeChecked();
    }
    let prompt = '';
    page.once('dialog', async dialog => { prompt = dialog.message(); await dialog.dismiss(); });
    await device.getByRole('button', { name: 'Sign out device' }).click();
    expect(prompt).toBe('Sign out TV · abcdef?');
    await device.getByRole('button', { name: /Stop playback/ }).click();
    await expect(page.getByRole('dialog', { name: /Stop playback on TV · abcdef/ })).toBeVisible();
    await page.keyboard.press('Escape');
    accept = true;
    await share.click();
    await expect.poll(() => waiting).toBe(true);
    await expect(share).not.toBeChecked();
    await expect(share).toBeDisabled();
    await expect(allow).toBeDisabled();
    release();
    await expect(share).toBeEnabled();
    await expect(share).toBeChecked();
    const effective = device.getByLabel('Household control is on while shared');
    await expect(effective).toBeChecked();
    await expect(effective).toBeDisabled();
  } finally { release(); await server.close(); }
});

test('manager demotion removes private history even if the next device list fails', async ({ page }) => {
  const server = await maintenanceServer();
  try {
    await page.clock.install();
    let manager = true;
    await consumerWire(page, server.origin, call => {
      if (call.method === 'Manage') return text(1, msg(
        text(1, msg(text(1, userId), text(2, 'Protocol user'), bit(4, Number(manager)), bit(5), text(6, 'house'))),
        text(2, 'House'), text(6, 'browser')
      ));
      if (call.method === 'Connect' && nested(call, 1).get(1)?.toString() === 'list') {
        return manager ? text(1, text(2, msg(text(1, 'other'), text(10, 'Private history title')))) : false;
      }
    });
    await page.goto(server.origin + '/settings');
    const devices = page.getByText('Devices and activity');
    await devices.click();
    const privateTitle = page.getByText('Private history title');
    await expect(privateTitle).toBeVisible();
    manager = false;
    await page.clock.fastForward(31_000);
    await expect(privateTitle).toHaveCount(0);
    await devices.click();
    await expect(page.getByText('Could not refresh devices.')).toBeVisible();
    await expect(privateTitle).toHaveCount(0);
  } finally { await server.close(); }
});

test('periodic account refresh replaces personal views on a profile revision change', async ({ page }) => {
  const server = await maintenanceServer();
  try {
    await page.clock.install();
    let revision = 'before';
    const calls = await consumerWire(page, server.origin, call => {
      if (call.method === 'Manage') return text(1, msg(
        text(1, msg(text(1, userId), text(2, 'Protocol user'), bit(5))), text(6, 'browser'), text(15, revision)
      ));
      if (call.method === 'GetHome') return text(1, msg(text(1, 'catalog'), text(2, 'Catalog')));
    });
    await page.goto(server.origin);
    const home = page.getByRole('heading', { name: 'Home', exact: true });
    await expect(home).toBeVisible();
    const original = await home.elementHandle();
    revision = 'after';
    await page.clock.fastForward(31_000);
    await expect.poll(() => calls.filter(call => call.method === 'GetHome').length).toBe(2);
    await expect(home).toBeVisible();
    expect(await original.evaluate(node => node.isConnected)).toBe(false);
  } finally { await server.close(); }
});

for (const route of ['/signin', '/maintenance']) test(`first claim remains available on ${route}`, async ({ page }) => {
  const server = await maintenanceServer();
  try {
    const calls = await consumerWire(page, server.origin, call => call.method === 'SignIn'
      ? text(1, msg(text(1, 'local'), bit(2))) : undefined);
    await page.goto(server.origin + route);
    await expect(page.getByLabel('Administrator claim code')).toBeVisible();
    expect(calls.map(call => call.method)).toEqual(['SignIn']);
    expect(server.calls).toEqual([]);
  } finally { await server.close(); }
});

test('status failure blocks personal reads', async ({ page }) => {
  const server = await maintenanceServer();
  try {
    const calls = await consumerWire(page, server.origin, call => call.method === 'SignIn' ? false : undefined);
    await page.goto(server.origin);
    await expect(page.getByRole('alert')).toContainText('Could not check sign-in');
    expect(calls.map(call => call.method)).toEqual(['SignIn']);
    expect(server.calls).toEqual([]);
  } finally { await server.close(); }
});

test('account selection, signed activity, approval, history switch and sign-out', async ({ page }) => {
  const server = await maintenanceServer();
  try {
    const user = '40000000-0000-4000-8000-000000000001';
    const member = msg(text(1, user), text(2, 'Viewer'), bit(5), text(6, 'household'));
    const token = 'test-only-session';
    let shared = false;
    const requests: string[] = [];
    const headers: string[] = [];
    page.on('request', request => {
      if (request.url().endsWith('/Manage') || request.url().endsWith('/Connect')) headers.push(request.headers().authorization);
    });
    await consumerWire(page, server.origin, call => {
      if (!['SignIn', 'Manage', 'Connect'].includes(call.method)) return;
      const action = nested(call, 1);
      const op = action.get(1)!.toString();
      requests.push(op);
      if (op === 'status') return text(1, msg(text(1, 'local'), text(3, msg(text(1, user), text(2, 'Viewer')))));
      if (op === 'select') return text(1, msg(text(1, 'local'), text(8, token), text(9, user)));
      if (op === 'approve') expect(action.get(3)?.toString()).toBe('1234-ABCD');
      if (op === 'history') shared = !!action.get(4);
      if (call.method === 'Manage') return text(1, msg(text(1, member), text(2, 'House'), text(3, member),
        text(6, 'browser'), text(11, 'shared'), bit(12, Number(shared)), text(13, msg(text(1, 'lib'), text(2, 'Shared films'), text(3, 'ready')))));
      if (op === 'list') return text(1, text(1, msg(text(1, 'other'), text(2, 'Television'), text(3, user), bit(7))));
      return text(1, Buffer.alloc(0));
    });
    await page.goto(`${server.origin}/signin`);
    await page.getByRole('button', { name: 'Viewer' }).click();
    await expect(page.getByRole('heading', { name: 'Settings' })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Jellyfin profile' })).toHaveCount(0);
    await expect.poll(() => requests).toContain('pulse');
    await page.getByText('Devices and activity').click();
    await expect(page.getByText(/Television/)).toBeVisible();
    await page.keyboard.press('Escape');
    const playback = page.getByRole('button', { name: 'Your profile' });
    await playback.click();
    await page.getByLabel('Audio language').fill('en');
    await page.getByRole('button', { name: 'Save', exact: true }).click();
    await expect(playback).toBeFocused();
    expect(requests).toContain('defaults');
    await page.getByRole('button', { name: 'Enter a device code' }).click();
    await page.getByLabel('Device code', { exact: true }).fill('1234-ABCD');
    page.once('dialog', dialog => dialog.accept());
    await page.getByRole('dialog').getByRole('button', { name: 'Approve device' }).click();
    await expect(page.getByRole('status').filter({ hasText: 'Device approved.' })).toBeVisible();
    await page.getByLabel('Use household profile').click();
    await expect(page.getByText('Household watch history and playback')).toBeVisible();
    await page.getByRole('link', { name: 'Libraries', exact: true }).click();
    await expect(page.getByText('Shared films')).toBeVisible();
    expect(server.calls).toEqual([]);
    expect(headers.length).toBeGreaterThanOrEqual(4);
    expect(headers.every(value => value === `Bearer ${token}`)).toBe(true);
    expect(await page.evaluate(() => JSON.stringify([localStorage, sessionStorage, location.href]))).not.toContain(token);
    await page.getByRole('link', { name: 'Settings', exact: true }).click();
    page.once('dialog', dialog => dialog.accept());
    await page.getByRole('button', { name: 'Sign out' }).click();
    await expect(page.getByRole('button', { name: 'Viewer' })).toBeVisible();
    expect(requests.filter(op => op === 'logout')).toHaveLength(1);
  } finally { await server.close(); }
});

test('catalog destinations filter actual item kinds independently of library names', async ({ page }) => {
  const server = await maintenanceServer();
  try {
    await consumerWire(page, server.origin, call => call.method === 'ListLibraryItems'
      ? msg(text(1, item('Film')), text(1, item('Show', 'series')), text(1, item('Set', 'collection'))) : undefined);
    await page.goto(server.origin);
    for (const [link, label] of [['Movies', 'Film'], ['Shows', 'Show'], ['Collections', 'Set']]) {
      await page.getByRole('link', { name: link, exact: true }).click();
      await expect(page.locator('.catalog .card')).toHaveCount(1);
      await expect(page.locator('.catalog .card')).toContainText(label);
    }
  } finally { await server.close(); }
});

test('OIDC return consumes the verifier once and strips the query before personal reads', async ({ page }) => {
  const server = await maintenanceServer();
  try {
    await page.addInitScript(() => sessionStorage.setItem(`screenroom.signin:${location.origin}`, 'test-verifier'));
    let finishes = 0;
    await consumerWire(page, server.origin, call => {
      if (call.method !== 'SignIn') throw new Error('Unexpected personal read');
      const action = nested(call, 1);
      if (action.get(1)?.toString() === 'finish') {
        finishes++;
        expect(action.get(4)?.toString()).toBe('test-verifier');
        expect(action.get(5)?.toString()).toBe('?code=test-code&state=test-state');
        return false;
      }
      return text(1, text(1, 'oidc'));
    });
    await page.goto(`${server.origin}/signin?code=test-code&state=test-state`);
    await expect(page.getByRole('alert')).toContainText('Sign-in failed');
    await expect(page).toHaveURL(`${server.origin}/signin`);
    expect(finishes).toBe(1);
    expect(await page.evaluate(() => sessionStorage.getItem(`screenroom.signin:${location.origin}`))).toBeNull();
  } finally { await server.close(); }
});

test('browser passes a discoverable credential through registration and login', async ({ page }) => {
  const server = await maintenanceServer();
  try {
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('WebAuthn.enable');
    await cdp.send('WebAuthn.addVirtualAuthenticator', { options: {
      protocol: 'ctap2', transport: 'internal', hasResidentKey: true, hasUserVerification: true,
      isUserVerified: true, automaticPresenceSimulation: true
    } });
    const finishes: { rawId: string; response: Record<string, string> }[] = [];
    const challenge = Buffer.alloc(32, 251).toString('base64url');
    const origin = server.origin.replace('127.0.0.1', 'localhost');
    await consumerWire(page, origin, call => {
      if (call.method !== 'SignIn') throw new Error('Unexpected personal read');
      const action = nested(call, 1);
      const op = action.get(1)?.toString();
      if (op === 'finish') {
        finishes.push(JSON.parse(action.get(5)!.toString()));
        return false;
      }
      if (op === 'register' || op === 'login') {
        const publicKey = op === 'register' ? {
          challenge, rp: { name: 'Test' }, user: { id: challenge, name: 'Test', displayName: 'Test' },
          pubKeyCredParams: [{ type: 'public-key', alg: -7 }],
          authenticatorSelection: { residentKey: 'required', userVerification: 'required' }
        } : { challenge, userVerification: 'required', allowCredentials: [] };
        return text(1, msg(text(1, 'passkey'), text(4, 'transaction'), text(7, JSON.stringify({ publicKey }))));
      }
      return text(1, text(1, 'passkey'));
    });
    await page.goto(`${origin}/signin`);
    await page.getByLabel('Display name').fill('Test');
    await page.getByLabel('Invitation code').fill('invite');
    await page.getByRole('button', { name: 'Create a passkey' }).click();
    await expect.poll(() => finishes.length).toBe(1);
    await page.getByRole('button', { name: 'Sign in with a passkey' }).click();
    await expect.poll(() => finishes.length).toBe(2);
    expect(finishes[0].rawId).toBe(finishes[1].rawId);
    expect(finishes[0].response.attestationObject).toMatch(/^[\w-]+$/);
    expect(finishes[1].response.userHandle).toBe(challenge);
    expect(finishes[1].response.signature).toMatch(/^[\w-]+$/);
  } finally { await server.close(); }
});
