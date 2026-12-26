import type { Plugin } from 'vite';

/** Adds the sync methods to a WASM client that lacks them, over the same gRPC-Web wire. Does nothing once the client has them. */
export const syncShim = (): Plugin => ({
  name: 'sync-shim', enforce: 'pre',
  transform(code, id) {
    if (!id.split('?')[0].endsWith('/src/lib/core/sync.ts')) return;
    return `${code.replace("import type { OperatorClient }", "import { OperatorClient }")}
if (!('get_sync' in OperatorClient.prototype)) {
  const varint = value => { const bytes = []; while (value >= 128) { bytes.push(value & 127 | 128); value >>>= 7; } return [...bytes, value]; };
  const field = (tag, body) => [...varint(tag * 8 + 2), ...varint(body.length), ...body];
  const text = (tag, value) => value ? field(tag, [...new TextEncoder().encode(value)]) : [];
  const call = async (rpc, message = []) => {
    const body = new Uint8Array([0, 0, 0, message.length >> 8, message.length & 255, ...message]);
    const response = await fetch('/screenroom.operator.v1.OperatorService/' + rpc, { method: 'POST', headers: { 'content-type': 'application/grpc-web+proto' }, body });
    const data = new Uint8Array(await response.arrayBuffer());
    if (!data.length || data[0] === 128) throw { code: /grpc-message: (\\\\w+)/.exec(new TextDecoder().decode(data))?.[1] ?? 'unavailable' };
    const size = new DataView(data.buffer).getUint32(1);
    let start = 6;
    while (data[start++] & 128);
    return JSON.parse(new TextDecoder().decode(data.subarray(start, 5 + size)));
  };
  Object.assign(OperatorClient.prototype, {
    get_sync: () => call('GetSync'),
    run_sync: source => call('RunSync', text(1, source)),
    list_sync_log: (source, run, after, limit) => call('ListSyncLog', [...text(1, source), ...text(2, run), ...field(5, [...text(1, after ?? ''), ...varint(16), ...varint(limit)])]),
  });
}`;
  },
});
