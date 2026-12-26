import { createBuilder } from 'vite';
await (await createBuilder({ logLevel: 'error' })).buildApp();
