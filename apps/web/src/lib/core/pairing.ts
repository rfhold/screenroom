import { writable } from 'svelte/store';

const pattern = /^[A-Z0-9]{4}-[A-Z0-9]{4}$/;
const lifetime = 300_000;
export type Pairing = { code: string; expires: number };
export const pendingPair = writable<Pairing | null>(null);
export function deviceCode(input: string) {
  const match = /^([a-f0-9]{4})[- ]?([a-f0-9]{4})$/i.exec(input.trim());
  return match ? `${match[1]}-${match[2]}`.toUpperCase() : '';
}
let timer: ReturnType<typeof setTimeout>;

export function pairingLink(address: string, code: string) {
  if (!pattern.test(code) || !/^https?:\/\/[^/?#@\\\s]+\/signin$/.test(address)) return '';
  try {
    const url = new URL(address);
    if (url.hostname.length > 253) return '';
    const local = ['localhost', '[::1]'].includes(url.hostname) || /^127\.\d+\.\d+\.\d+$/.test(url.hostname);
    if (url.protocol !== 'https:' && !local) return '';
    return `${url.origin}/signin#pair=${code}`;
  } catch { return ''; }
}

export function clearPair() {
  clearTimeout(timer);
  pendingPair.set(null);
}

export function receivePair(url: URL, expires = Date.now() + lifetime) {
  clearPair();
  const code = url.hash.slice(6);
  const remaining = expires - Date.now();
  if (!url.hash.startsWith('#pair=') || url.search || !pairingLink(url.origin + url.pathname, code) ||
      !Number.isFinite(expires) || remaining <= 0 || remaining > lifetime) return;
  pendingPair.set({ code, expires });
  timer = setTimeout(clearPair, remaining);
}
