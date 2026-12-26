import { createBuilder } from 'vite';
import { syncShim } from './sync-shim.ts';
await (await createBuilder({ logLevel: 'error', plugins: [syncShim()] })).buildApp();
