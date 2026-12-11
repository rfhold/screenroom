declare global {
  interface Window {
    __SCREENROOM_USER_ID__?: string;
  }
}

const previewEndpoint = 'https://preview-screenroom.holdenitdown.net';
const previewUserId = '2f0a7280-084b-55e6-7eb5-3fbec79a4075';
const defaultSelector = (endpoint: string) => endpoint === previewEndpoint ? previewUserId : '';

export function webConfig() {
  const selector = typeof window === 'undefined' ? undefined : window.__SCREENROOM_USER_ID__;
  if (typeof window !== 'undefined' && (selector !== undefined || import.meta.env.VITE_SCREENROOM_SAME_ORIGIN === '1')) {
    const endpoint = window.location.origin;
    return { endpoint, user_id: selector ?? defaultSelector(endpoint) };
  }
  const endpoint = import.meta.env.VITE_SCREENROOM_API_ENDPOINT || previewEndpoint;
  return {
    endpoint,
    user_id: import.meta.env.VITE_SCREENROOM_USER_ID ?? defaultSelector(endpoint)
  };
}
