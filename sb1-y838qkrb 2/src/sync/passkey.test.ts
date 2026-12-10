import { describe, expect, it } from 'vitest';
import { assertionToJson, b64urlDecode, b64urlEncode, toCreationOptions, toRequestOptions } from './passkey';

describe('passkey encoding for webauthn-rs', () => {
  it('base64url round-trips every byte value without padding', () => {
    const bytes = new Uint8Array(256).map((_, i) => i);
    const enc = b64urlEncode(bytes);
    expect(enc).not.toMatch(/[+/=]/);
    expect([...b64urlDecode(enc)]).toEqual([...bytes]);
    expect(b64urlEncode(new Uint8Array([251, 255]))).toBe('-_8');
  });

  it('decodes the binary fields of creation options', () => {
    const opts = toCreationOptions({
      publicKey: {
        challenge: 'AQID',
        rp: { id: 'trailmedic.org', name: 'TrailMedic' },
        user: { id: 'BAU', name: 'x', displayName: 'x' },
        pubKeyCredParams: [{ type: 'public-key', alg: -7 }],
        excludeCredentials: [{ id: 'Bg', type: 'public-key' }],
      },
    });
    expect([...(opts.challenge as Uint8Array)]).toEqual([1, 2, 3]);
    expect([...(opts.user.id as Uint8Array)]).toEqual([4, 5]);
    expect([...(opts.excludeCredentials![0].id as Uint8Array)]).toEqual([6]);
    expect(opts.rp.id).toBe('trailmedic.org');
  });

  it('decodes request options with no allowed credentials (discoverable passkey)', () => {
    const opts = toRequestOptions({ publicKey: { challenge: 'BwgJ', rpId: 'trailmedic.org' } });
    expect([...(opts.challenge as Uint8Array)]).toEqual([7, 8, 9]);
    expect(opts.allowCredentials).toEqual([]);
  });

  it('encodes an assertion as webauthn-rs reads it', () => {
    const buf = (...b: number[]) => new Uint8Array(b).buffer;
    const cred = {
      id: 'abc',
      rawId: buf(1),
      type: 'public-key',
      response: { authenticatorData: buf(2), clientDataJSON: buf(3), signature: buf(4), userHandle: buf(5) },
      getClientExtensionResults: () => ({}),
    } as unknown as PublicKeyCredential;
    const json = assertionToJson(cred) as { response: Record<string, unknown> };
    expect(json.response).toMatchObject({ authenticatorData: 'Ag', clientDataJSON: 'Aw', signature: 'BA', userHandle: 'BQ' });
  });
});
