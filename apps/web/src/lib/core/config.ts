const previewEndpoint = 'https://preview-screenroom.holdenitdown.net';

export function configuredServer() {
  const endpoint = typeof window !== 'undefined' && import.meta.env.VITE_SCREENROOM_SAME_ORIGIN === '1'
    ? window.location.origin : import.meta.env.VITE_SCREENROOM_API_ENDPOINT || previewEndpoint;
  return { endpoint };
}

let signedIn = '';
export function setPrincipal(id: string) { signedIn = id; }
export function webConfig() {
  return { ...configuredServer(), user_id: signedIn };
}
