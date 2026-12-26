import type { OperatorSync, OperatorSyncLogEntry, OperatorSyncRun, SyncResult } from './sync';

export const resultLabels: Record<SyncResult, string> = {
  running: 'Running', succeeded: 'Succeeded', partial: 'Finished with problems', failed: 'Failed', cancelled: 'Cancelled'
};
const phases = {
  libraries: 'Reading libraries', titles: 'Reading titles', collections: 'Reading collections', artwork: 'Saving posters', finishing: 'Finishing'
};
export const phaseLabel = (run: OperatorSyncRun) => run.phase ? phases[run.phase] ?? 'Syncing' : 'Starting';
export const percent = (done: number | null, total: number | null) =>
  done === null || !total ? null : Math.min(100, Math.max(0, Math.floor(done / total * 100)));
export const number = (value: number) => value.toLocaleString('en-US');
export const counted = (value: number, one: string, many = `${one}s`) => `${number(value)} ${value === 1 ? one : many}`;
export const pollDelay = (sync: OperatorSync | null) => sync?.jobs.some(job => job.state === 'running' || job.current) ? 3_000 : 30_000;

const units = [['day', 86_400], ['hour', 3_600], ['minute', 60]] as const;
/** The largest unit, such as "3 hours". */
export function span(seconds: number) {
  const whole = Math.max(0, Math.round(seconds));
  for (const [name, size] of units) if (whole >= size) return counted(Math.round(whole / size), name);
  return 'less than a minute';
}
export const between = (from: string, to: string) => (Date.parse(to) - Date.parse(from)) / 1000;
export function ago(at: string, now: string) {
  const seconds = between(at, now);
  return seconds < 60 ? 'just now' : `${span(seconds)} ago`;
}
export function due(at: string | null, now: string) {
  if (!at) return 'Not scheduled';
  const seconds = between(now, at);
  return seconds < 60 ? 'Any moment now' : `In ${span(seconds)}`;
}
export const clock = (at: string) => new Date(at).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
export const moment = (at: string) => new Date(at).toLocaleString(undefined, { day: 'numeric', month: 'short', hour: 'numeric', minute: '2-digit' });

export type LogFilter = 'all' | 'warning' | 'error';
export const filterLog = (entries: OperatorSyncLogEntry[], filter: LogFilter) =>
  filter === 'all' ? entries : entries.filter(entry => entry.level === 'error' || entry.level === filter);
/** Adds a fresh first page to what is loaded; null when it no longer overlaps. */
export function mergeLog(loaded: OperatorSyncLogEntry[], fresh: OperatorSyncLogEntry[]) {
  if (!loaded.length) return fresh;
  const known = new Set(loaded.map(entry => entry.id));
  const added = fresh.filter(entry => !known.has(entry.id));
  return added.length === fresh.length && fresh.length ? null : [...added, ...loaded];
}
