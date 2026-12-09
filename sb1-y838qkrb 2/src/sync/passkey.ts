// Passkey (WebAuthn) sign-in against tm-server. The phone's own passkey manager makes and
// keeps the key; the server sees only the public half. No password, no email.

import type { ServerClient, TokenResponse } from './api';

export function b64urlEncode(buf: ArrayBuffer | Uint8Array): string {
  const bytes = buf instanceof Uint8Array ? buf : new Uint8Array(buf);
  let s = '';
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

export function b64urlDecode(s: string): Uint8Array {
  const norm = s.replace(/-/g, '+').replace(/_/g, '/');
  const padded = norm + '='.repeat((4 - (norm.length % 4)) % 4);
  const bin = atob(padded);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

type Json = Record<string, unknown>;

interface CredDescriptorJson {
  id: string;
  type: string;
  transports?: string[];
}

/** webauthn-rs sends `{publicKey: {...}}` with binary fields as base64url strings. */
export function toCreationOptions(options: Json): PublicKeyCredentialCreationOptions {
  const pk = (options.publicKey ?? options) as Json;
  const user = pk.user as Json;
  return {
    ...(pk as unknown as PublicKeyCredentialCreationOptions),
    challenge: b64urlDecode(pk.challenge as string),
    user: { ...(user as unknown as PublicKeyCredentialUserEntity), id: b64urlDecode(user.id as string) },
    excludeCredentials: ((pk.excludeCredentials as CredDescriptorJson[] | undefined) ?? []).map((c) => ({
      ...(c as unknown as PublicKeyCredentialDescriptor),
      id: b64urlDecode(c.id),
    })),
  };
}

export function toRequestOptions(options: Json): PublicKeyCredentialRequestOptions {
  const pk = (options.publicKey ?? options) as Json;
  return {
    ...(pk as unknown as PublicKeyCredentialRequestOptions),
    challenge: b64urlDecode(pk.challenge as string),
    allowCredentials: ((pk.allowCredentials as CredDescriptorJson[] | undefined) ?? []).map((c) => ({
      ...(c as unknown as PublicKeyCredentialDescriptor),
      id: b64urlDecode(c.id),
    })),
  };
}

/** The JSON shape webauthn-rs reads for a new passkey (RegisterPublicKeyCredential). */
export function registrationToJson(cred: PublicKeyCredential): Json {
  const r = cred.response as AuthenticatorAttestationResponse;
  const transports = typeof r.getTransports === 'function' ? r.getTransports() : undefined;
  return {
    id: cred.id,
    rawId: b64urlEncode(cred.rawId),
    type: cred.type,
    response: {
      attestationObject: b64urlEncode(r.attestationObject),
      clientDataJSON: b64urlEncode(r.clientDataJSON),
      ...(transports ? { transports } : {}),
    },
    extensions: cred.getClientExtensionResults?.() ?? {},
  };
}

/** The JSON shape webauthn-rs reads for a sign-in (PublicKeyCredential). */
export function assertionToJson(cred: PublicKeyCredential): Json {
  const r = cred.response as AuthenticatorAssertionResponse;
  return {
    id: cred.id,
    rawId: b64urlEncode(cred.rawId),
    type: cred.type,
    response: {
      authenticatorData: b64urlEncode(r.authenticatorData),
      clientDataJSON: b64urlEncode(r.clientDataJSON),
      signature: b64urlEncode(r.signature),
      userHandle: r.userHandle ? b64urlEncode(r.userHandle) : null,
    },
    extensions: cred.getClientExtensionResults?.() ?? {},
  };
}

export function passkeysSupported(): boolean {
  return typeof window !== 'undefined' && 'PublicKeyCredential' in window && !!navigator.credentials;
}

interface StartResponse {
  ceremony_id: string;
  options: Json;
}

/** Make a new account: the passkey manager creates a key, the server stores its public half. */
export async function createAccount(client: ServerClient): Promise<TokenResponse> {
  const start = await client.post<StartResponse>('/v1/auth/register/start', { label: 'TrailMedic' });
  const cred = (await navigator.credentials.create({ publicKey: toCreationOptions(start.options) })) as PublicKeyCredential | null;
  if (!cred) throw new Error('No passkey was created.');
  const tokens = await client.post<TokenResponse>('/v1/auth/register/finish', {
    ceremony_id: start.ceremony_id,
    credential: registrationToJson(cred),
  });
  await client.storeTokens(tokens);
  return tokens;
}

export async function signIn(client: ServerClient): Promise<TokenResponse> {
  const start = await client.post<StartResponse>('/v1/auth/login/start', {});
  const cred = (await navigator.credentials.get({ publicKey: toRequestOptions(start.options) })) as PublicKeyCredential | null;
  if (!cred) throw new Error('No passkey was chosen.');
  const tokens = await client.post<TokenResponse>('/v1/auth/login/finish', {
    ceremony_id: start.ceremony_id,
    credential: assertionToJson(cred),
  });
  await client.storeTokens(tokens);
  return tokens;
}
