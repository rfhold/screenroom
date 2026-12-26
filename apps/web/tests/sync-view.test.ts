import { test } from 'node:test';
import assert from 'node:assert/strict';
import { ago, due, filterLog, mergeLog, percent, pollDelay, span } from '../src/lib/core/sync-view.ts';
import type { OperatorSync, OperatorSyncLogEntry } from '../src/lib/core/sync.ts';

const now = '2030-01-01T12:00:00Z';
const entry = (id: string, level: OperatorSyncLogEntry['level'] = 'info') => ({ id, level }) as OperatorSyncLogEntry;

test('times read as plain words', () => {
  assert.equal(span(59), 'less than a minute');
  assert.equal(span(60), '1 minute');
  assert.equal(span(21_600), '6 hours');
  assert.equal(span(172_800), '2 days');
  assert.equal(ago('2030-01-01T11:59:30Z', now), 'just now');
  assert.equal(ago('2030-01-01T09:00:00Z', now), '3 hours ago');
  assert.equal(due(null, now), 'Not scheduled');
  assert.equal(due('2030-01-01T11:00:00Z', now), 'Any moment now');
  assert.equal(due('2030-01-02T12:00:00Z', now), 'In 1 day');
});
test('progress is unknown without a total and never rounds up to finished', () => {
  assert.equal(percent(null, 10), null);
  assert.equal(percent(3, null), null);
  assert.equal(percent(0, 0), null);
  assert.equal(percent(9_999, 10_000), 99);
  assert.equal(percent(12, 10), 100);
});
test('polling is quick only while something runs', () => {
  const sync = (state: string) => ({ as_of: now, jobs: [{ state, current: null }] }) as unknown as OperatorSync;
  assert.equal(pollDelay(null), 30_000);
  assert.equal(pollDelay(sync('waiting')), 30_000);
  assert.equal(pollDelay(sync('running')), 3_000);
});
test('problems include errors, and errors stand alone', () => {
  const entries = [entry('a'), entry('b', 'warning'), entry('c', 'error')];
  assert.deepEqual(filterLog(entries, 'all').length, 3);
  assert.deepEqual(filterLog(entries, 'warning').map(item => item.id), ['b', 'c']);
  assert.deepEqual(filterLog(entries, 'error').map(item => item.id), ['c']);
});
test('new entries join the loaded ones, and a gap starts over', () => {
  assert.deepEqual(mergeLog([entry('b'), entry('a')], [entry('c'), entry('b')])!.map(item => item.id), ['c', 'b', 'a']);
  assert.equal(mergeLog([entry('a')], [entry('d'), entry('c')]), null);
  assert.deepEqual(mergeLog([], [entry('a')])!.map(item => item.id), ['a']);
});
