import http from 'node:http';
import { once } from 'node:events';
import { fileURLToPath } from 'node:url';
import { createServer, preview } from 'vite';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { decodeOperator, operatorFrame, operatorReply } from './operator-wire';
import type { OperatorSyncJob, OperatorSyncLogEntry, OperatorSyncRun } from '../src/lib/core/sync';

export const sourceId = '00000000-0000-4000-8000-000000000001';
import { accountFixture, decode } from './public-consumer-wire';
export { userId } from './public-consumer-wire';
const minutes = (count: number) => new Date(Date.now() + count * 60_000).toISOString();
export const runId = (index: number) => `00000000-0000-4000-8000-${(1000 + index).toString(16).padStart(12, '0')}`;

export function syncRun(index: number, result: OperatorSyncRun['result'], changes: Partial<OperatorSyncRun> = {}): OperatorSyncRun {
  const hours = index * 6;
  return {
    id: runId(index), started_at: minutes(-hours * 60 - 40), finished_at: result === 'running' ? null : minutes(-hours * 60 - 12), result,
    trigger: index % 5 === 3 ? 'manual' : 'automatic', phase: result === 'running' ? 'artwork' : null, done: result === 'running' ? 8412 : null,
    total: result === 'running' ? 19640 : null, titles: 19640, artwork_saved: 312 + index * 7, problems: result === 'failed' ? 3 : result === 'partial' ? 14 : 0,
    reason: null, message: null, ...changes,
  };
}
const outcomes = ['succeeded', 'partial', 'succeeded', 'failed', 'succeeded', 'cancelled'] as const;
export function syncJob(changes: Partial<OperatorSyncJob> = {}): OperatorSyncJob {
  return {
    source_id: sourceId, connection_name: 'Test Jellyfin server', server_version: '12.4.0', state: 'waiting', interval_seconds: 21600, next_run_at: minutes(195),
    libraries: [
      { id: 'library-0', title: 'Movies', kind: 'movies', titles: 11204, posters: 10980, missing_posters: 131 },
      { id: 'library-1', title: 'Shows', kind: 'television', titles: 1316, posters: 1316, missing_posters: 0 },
      { id: 'library-2', title: 'Collections', kind: 'collections', titles: 1, posters: 0, missing_posters: 1 },
    ],
    current: null, history: Array.from({ length: 14 }, (_, index) => syncRun(index, outcomes[index % outcomes.length], outcomes[index % outcomes.length] === 'failed'
      ? { message: 'Jellyfin stopped answering. Check that the server is running.', reason: 'provider_unavailable' }
      : outcomes[index % outcomes.length] === 'partial' ? { message: '14 posters could not be saved. The next sync tries them again.', reason: 'artwork_failed' } : {})),
    ...changes,
  };
}
export function syncLog(count = 24): OperatorSyncLogEntry[] {
  return Array.from({ length: count }, (_, index) => {
    const level = index % 12 === 3 ? 'error' : index % 6 === 1 ? 'warning' : 'info';
    return {
      id: `entry-${index}`, at: minutes(-12 - index), level, event: level === 'info' ? 'step' : 'artwork', code: level === 'info' ? null : 'provider_timeout',
      title: level === 'info' ? null : `Test title ${index}`, attempt: level === 'warning' ? 2 : level === 'error' ? 5 : null,
      message: level === 'error' ? 'The poster could not be downloaded.' : level === 'warning' ? 'Jellyfin did not answer in time. Trying again.' : 'Saved 200 posters.',
    };
  });
}

async function listen(server: http.Server) {
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  return `http://127.0.0.1:${(server.address() as import('node:net').AddressInfo).port}`;
}
export type Options = {
  empty?: boolean; missingUser?: boolean; discoveryError?: string; saveError?: string; ambiguousSave?: boolean; delayedDiscovery?: boolean; delayedSave?: boolean;
  manyLibraries?: boolean; delayedSync?: boolean; runError?: string; production?: boolean; jobs?: OperatorSyncJob[]; log?: OperatorSyncLogEntry[];
};
export async function maintenanceServer(enabled = true, options: Options = {}) {
  const calls: ReturnType<typeof decodeOperator>[] = [];
  const state = { enabled, jobs: options.empty ? [] : options.jobs ?? [syncJob()], log: options.log ?? syncLog() };
  const receipts = new Set<string>();
  let releaseDiscovery = () => {}, releaseSave = () => {}, releaseSync = () => {};
  const upstream = http.createServer(async (req, res) => {
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    if (req.url?.startsWith('/screenroom.user.v1.AccountService/')) {
      const payload = accountFixture({ method: req.url.split('/').at(-1)!, fields: decode(Buffer.concat(chunks).subarray(5)) }, options.missingUser);
      res.setHeader('content-type', 'application/grpc-web+proto');
      res.end(Buffer.concat([
        operatorFrame(0, payload!),
        operatorFrame(128, Buffer.from('grpc-status: 0\r\n')),
      ]));
      return;
    }
    const call = decodeOperator(req.url!, Buffer.concat(chunks));
    calls.push(call);
    res.setHeader('content-type', 'application/grpc-web+proto');
    const send = (value: unknown) => res.end(operatorReply(JSON.stringify(value)));
    const fail = (code: string, status = 409) =>
      res.end(operatorFrame(128, Buffer.from(`grpc-status: ${status === 400 ? 3 : status === 404 ? 5 : status === 503 ? 14 : 6}\r\ngrpc-message: ${code}\r\n`)));
    if (!state.enabled) return fail('unavailable', 503);
    const job = state.jobs.find(entry => entry.source_id === call.sourceId);
    switch (call.rpc) {
      case 'DiscoverConnection':
        if (options.delayedDiscovery) await new Promise<void>(resolve => { releaseDiscovery = resolve; });
        if (options.discoveryError) return fail(options.discoveryError, options.discoveryError === 'discovery_unavailable' ? 503 : 400);
        return send({
          server: { id: 'test-server', name: 'Test Jellyfin server', version: '12.4.0' },
          profiles: [{ id: 'profile-one', name: 'Library owner', hidden: false }, { id: 'hidden-profile', name: 'Hidden profile', hidden: true }],
          libraries: [
            ...Array.from({ length: options.manyLibraries ? 33 : 2 }, (_, i) => ({ id: `library-${i}`, name: `Library ${i + 1}`, kind: i === 1 ? 'television' : 'movies', supported: true })),
            { id: 'collection-one', name: 'Collections one', kind: 'collections', supported: true },
            { id: 'collection-two', name: 'Collections two', kind: 'collections', supported: true },
            { id: 'music', name: 'Music', kind: 'unsupported', supported: false },
          ],
        });
      case 'SaveConnection': {
        if (options.delayedSave) await new Promise<void>(resolve => { releaseSave = resolve; });
        if (options.saveError) return fail(options.saveError, options.saveError === 'server_identity_mismatch' ? 409 : 400);
        const input = JSON.parse(call.body), first = !receipts.has(input.request_id);
        receipts.add(input.request_id);
        state.jobs = [syncJob({ state: 'running', current: syncRun(99, 'running', { phase: 'libraries', done: null, total: null, titles: 0 }), history: [], libraries: [] })];
        if (first && options.ambiguousSave) return fail('unavailable', 503);
        return send({
          connection: { id: runId(500), source_id: sourceId, source_key: 'test-server', display_name: 'Test Jellyfin server', server_version: '12.4.0', state: 'ready' },
          policy_id: runId(501), policy_version: 1, run_id: runId(99),
        });
      }
      case 'GetSync':
        if (options.delayedSync) await new Promise<void>(resolve => { releaseSync = resolve; });
        return send({ as_of: new Date().toISOString(), jobs: state.jobs });
      case 'RunSync':
        if (options.runError) return fail(options.runError, 503);
        if (!job) return fail('not_found', 404);
        job.current ??= syncRun(98, 'running', { started_at: minutes(0), trigger: 'manual', phase: 'libraries', done: null, total: null, titles: 0, artwork_saved: 0 });
        job.state = 'running';
        return send({ run: job.current });
      case 'ListSyncLog': {
        const start = call.after ? state.log.findIndex(entry => entry.id === call.after) + 1 : 0, items = state.log.slice(start, start + 200);
        return send({ items, next_after: start + 200 < state.log.length ? items.at(-1)!.id : null });
      }
      default: return fail('not_found', 404);
    }
  });
  const target = await listen(upstream), reservation = http.createServer(), origin = await listen(reservation);
  await new Promise<void>(resolve => reservation.close(() => resolve()));
  process.env.VITE_SCREENROOM_SAME_ORIGIN = '1';
  process.env.VITE_SCREENROOM_API_ENDPOINT = origin;
  const root = fileURLToPath(new URL('..', import.meta.url));
  const config = { root, configFile: `${root}/vite.config.ts`, clearScreen: false };
  const address = { host: '127.0.0.1', port: Number(new URL(origin).port), strictPort: true, proxy: { '/screenroom.operator.v1.OperatorService/': target, '/screenroom.user.v1.AccountService/': target } };
  const closeUpstream = async () => { upstream.closeAllConnections(); await new Promise<void>(resolve => upstream.close(() => resolve())); };
  let closeWeb: () => Promise<void>;
  try {
    if (options.production) {
      await promisify(execFile)(process.execPath, ['--experimental-strip-types', 'e2e/build-production.mjs'], { cwd: root, timeout: 90_000 });
      const web = await preview({ ...config, preview: address }), server = web.httpServer as http.Server;
      closeWeb = async () => { server.closeAllConnections(); await new Promise<void>(resolve => server.close(() => resolve())); };
    } else {
      const web = await createServer({ ...config, server: address });
      await web.listen();
      closeWeb = () => web.close();
    }
  } catch (cause) { await closeUpstream(); throw cause; }
  const release = { discovery: () => releaseDiscovery(), save: () => releaseSave(), sync: () => releaseSync() };
  return {
    origin, calls, state, releaseDiscovery: release.discovery, releaseSave: release.save, releaseSync: release.sync,
    close: async () => { release.discovery(); release.save(); release.sync(); await closeWeb(); await closeUpstream(); },
  };
}
