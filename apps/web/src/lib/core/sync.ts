import type { OperatorClient } from '../../../../../target/client-core/wasm/screenroom_client_core';

// The sync API contract. These types and the cast below give way to the shared client's own once it has the methods.
export type SyncResult = 'running' | 'succeeded' | 'partial' | 'failed' | 'cancelled';
export type OperatorSyncLibrary = { id: string; title: string; kind: 'movies' | 'television' | 'collections' | null; titles: number; posters: number; missing_posters: number };
export type OperatorSyncRun = {
  id: string; started_at: string; finished_at: string | null; result: SyncResult; trigger: 'automatic' | 'manual' | null;
  phase: 'libraries' | 'titles' | 'collections' | 'artwork' | 'finishing' | null; done: number | null; total: number | null;
  titles: number; artwork_saved: number; problems: number; reason: string | null; message: string | null;
};
export type OperatorSyncJob = {
  source_id: string; connection_name: string; server_version: string | null; state: 'running' | 'waiting' | 'off'; interval_seconds: number;
  next_run_at: string | null; libraries: OperatorSyncLibrary[]; current: OperatorSyncRun | null; history: OperatorSyncRun[];
};
export type OperatorSync = { as_of: string; jobs: OperatorSyncJob[] };
export type OperatorSyncLogEntry = {
  id: string; at: string; level: 'info' | 'warning' | 'error'; event: string; code: string | null;
  title: string | null; attempt: number | null; message: string;
};
export type OperatorSyncLog = { items: OperatorSyncLogEntry[]; next_after: string | null };
type SyncMethods = {
  get_sync(): Promise<OperatorSync>;
  run_sync(source_id: string): Promise<{ run: OperatorSyncRun }>;
  list_sync_log(source_id: string, run_id: string, after: string | null, limit: number): Promise<OperatorSyncLog>;
};

function sync(client: OperatorClient) {
  const methods = client as unknown as SyncMethods;
  if (typeof methods.get_sync !== 'function') throw { code: 'sync_unsupported' };
  return methods;
}
export const getSync = async (client: OperatorClient) => sync(client).get_sync();
export const runSync = async (client: OperatorClient, source: string) => sync(client).run_sync(source);
export const listSyncLog = async (client: OperatorClient, source: string, run: string, after: string | null = null, limit = 200) =>
  sync(client).list_sync_log(source, run, after, limit);
