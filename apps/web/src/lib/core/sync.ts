import type { OperatorClient, OperatorSyncRun } from '../../../../../target/client-core/wasm/screenroom_client_core';

export type { OperatorSync, OperatorSyncJob, OperatorSyncLibrary, OperatorSyncLog, OperatorSyncLogEntry, OperatorSyncRun } from '../../../../../target/client-core/wasm/screenroom_client_core';
export type SyncResult = OperatorSyncRun['result'];

export const getSync = (client: OperatorClient) => client.get_sync();
export const runSync = (client: OperatorClient, source: string) => client.run_sync(source);
export const listSyncLog = (client: OperatorClient, source: string, run: string, after: string | null = null, limit = 200) =>
  client.list_sync_log(source, run, after, limit);
