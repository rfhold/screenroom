import assert from 'node:assert/strict';
import { test } from 'node:test';
import { get } from 'svelte/store';
import { clearPair, deviceCode, pairingLink, pendingPair, receivePair } from '../src/lib/core/pairing.ts';

test('manual entry keeps only a complete human code', () => {
  for (const value of ['abcd1234', ' ABCD-1234 ', 'AbCd 1234']) assert.equal(deviceCode(value), 'ABCD-1234');
  for (const value of ['abcd123', 'XXXX-1234', 'abcd1234&x', '1234--ABCD']) assert.equal(deviceCode(value), '');
});

test('pairing allows only public signin links and human codes', () => {
  for (const origin of ['https://screen.test', 'http://127.0.0.1:8080', 'http://localhost', 'http://[::1]']) {
    assert.equal(pairingLink(`${origin}/signin`, '0123-ABCD'), `${origin}/signin#pair=0123-ABCD`);
  }
  for (const address of ['http://screen.test/signin', 'http://127.1.test/signin', 'https://user@screen.test/signin',
    'https://screen.test/signin?token=x', 'https://screen.test/signin#x', 'https://screen.test/a/../signin',
    '/signin', 'invalid', 'javascript:alert(1)', 'https://screen.test/signin/']) {
    assert.equal(pairingLink(address, '0123-ABCD'), '');
  }
  for (const code of ['0123-ABCD&token=x', '0123ABCD', 'transaction', '1234-ABCD#']) {
    assert.equal(pairingLink('https://screen.test/signin', code), '');
  }
});

test('only a fresh pairing can be reviewed', () => {
  const url = new URL('https://screen.test/signin#pair=1234-ABCD');
  receivePair(url);
  assert.equal(get(pendingPair)?.code, '1234-ABCD');
  clearPair();
  assert.equal(get(pendingPair), null);
  receivePair(url, Date.now() - 1);
  assert.equal(get(pendingPair), null);
  receivePair(url, Date.now() + 600000);
  assert.equal(get(pendingPair), null);
});
