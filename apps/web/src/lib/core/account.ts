import type { AccountAction, AccountView, Client, DeviceAction, SignInAction } from '../../../../../target/client-core/wasm/screenroom_client_core';

export type Account = {
  view: AccountView;
  update: (next: AccountView) => void;
  logout: () => void;
};
export function signIn(api: Client, operation: string, fields: Partial<SignInAction> = {}) {
  return api.signIn({ operation, name: '', code: '', transaction: '', credential: '', ...fields });
}
export function manage(api: Client, operation: string, fields: Partial<AccountAction> = {}) {
  return api.manage({ operation, target: '', value: '', enabled: false, settings: null, profile_id: '', ...fields });
}
export function connect(api: Client, operation: string, fields: Partial<DeviceAction> = {}) {
  return api.connect({ operation, target: '', name: '', item_id: '', title: '', state: '', position_ms: 0,
    duration_ms: 0, message: '', session_id: '', ...fields });
}

function bytes(value: string) {
  return Uint8Array.from(atob(value.replaceAll('-', '+').replaceAll('_', '/')), char => char.charCodeAt(0));
}
function base64(value: ArrayBuffer) {
  return btoa(Array.from(new Uint8Array(value), n => String.fromCharCode(n)).join(''))
    .replaceAll('+', '-').replaceAll('/', '_').replace(/=+$/, '');
}

export async function passkey(options: string, register: boolean, signal: AbortSignal) {
  const { publicKey } = JSON.parse(options);
  publicKey.challenge = bytes(publicKey.challenge);
  if (register) publicKey.user.id = bytes(publicKey.user.id);
  for (const descriptor of publicKey.allowCredentials ?? publicKey.excludeCredentials ?? []) {
    descriptor.id = bytes(descriptor.id);
  }
  const result = register ? await navigator.credentials.create({ publicKey, signal })
    : await navigator.credentials.get({ publicKey, signal });
  if (!(result instanceof PublicKeyCredential)) throw new Error('Missing credential');
  const response = result.response;
  const fields = response instanceof AuthenticatorAttestationResponse
    ? { attestationObject: base64(response.attestationObject), transports: response.getTransports?.() }
    : response instanceof AuthenticatorAssertionResponse
      ? { authenticatorData: base64(response.authenticatorData), signature: base64(response.signature),
          userHandle: response.userHandle && base64(response.userHandle) } : {};
  return JSON.stringify({ id: result.id, type: result.type, rawId: base64(result.rawId),
    extensions: result.getClientExtensionResults(), response: { clientDataJSON: base64(response.clientDataJSON), ...fields } });
}
