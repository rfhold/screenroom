import { attachBackend } from './backend.mjs';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../../../', import.meta.url));
process.env.SCREENROOM_BACKEND_DESCRIPTOR ||= `${root}/build/backend-runtime/${process.env.SCREENROOM_BACKEND_PROJECT || 'screenroom-local'}/descriptor.json`;
await attachBackend('web-e2e-preflight');
