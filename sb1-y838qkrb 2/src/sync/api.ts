// Client for tm-server (crates/tm-server). Used only when the person has turned sync on
// and signed in with a passkey. Nothing medical is decided by the server; it stores and
// returns what the phone sends.

import { kvDelete, kvGet, kvSet } from '../storage/db';

export const SERVER_URL: string = (import.meta.env.VITE_TM_SERVER_URL ?? '').replace(/\/+$/, '');

export interface TokenResponse {
  account_id: string;
  access_token: string;
  access_expires_in: number;
  refresh_token: string;
  refresh_expires_in: number;
}

export class HttpError extends Error {
  readonly status: number;
  readonly body: Record<string, unknown>;
  constructor(status: number, body: Record<string, unknown>) {
    super(`HTTP ${status}${typeof body.error === 'string' ? `: ${body.error}` : ''}`);
    this.name = 'HttpError';
    this.status = status;
    this.body = body;
  }
}

export class SignedOutError extends Error {
  constructor() {
    super('Not signed in');
    this.name = 'SignedOutError';
  }
}

const REFRESH_KEY = 'auth_refresh_token';

interface LockManagerLike {
  request<T>(name: string, cb: () => Promise<T>): Promise<T>;
}

export class ServerClient {
  readonly baseUrl: string;
  private readonly fetchImpl: typeof fetch;
  private access: { token: string; expiresAt: number } | null = null;
  private refreshing: Promise<void> | null = null;

  constructor(baseUrl: string, fetchImpl?: typeof fetch) {
    this.baseUrl = baseUrl.replace(/\/+$/, '');
    // Bind so a test double or the window's fetch keeps its `this`.
    this.fetchImpl = fetchImpl ?? ((...args) => fetch(...args));
  }

  private async raw(method: string, path: string, body?: unknown, token?: string): Promise<Response> {
    const headers: Record<string, string> = {};
    if (body !== undefined) headers['Content-Type'] = 'application/json';
    if (token) headers.Authorization = `Bearer ${token}`;
    return this.fetchImpl(`${this.baseUrl}${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
      credentials: 'omit',
      cache: 'no-store',
    });
  }

  private static async parse(res: Response): Promise<Record<string, unknown>> {
    const text = await res.text();
    if (!text) return {};
    try {
      return JSON.parse(text) as Record<string, unknown>;
    } catch {
      return { error: 'not_json' };
    }
  }

  /** Unauthenticated call (passkey ceremonies). */
  async post<T>(path: string, body: unknown): Promise<T> {
    const res = await this.raw('POST', path, body);
    const parsed = await ServerClient.parse(res);
    if (!res.ok) throw new HttpError(res.status, parsed);
    return parsed as T;
  }

  async storeTokens(t: TokenResponse): Promise<void> {
    await kvSet(REFRESH_KEY, t.refresh_token);
    this.access = { token: t.access_token, expiresAt: Date.now() + (t.access_expires_in - 30) * 1000 };
  }

  async hasRefreshToken(): Promise<boolean> {
    return Boolean(await kvGet<string>(REFRESH_KEY));
  }

  async forgetTokens(): Promise<void> {
    this.access = null;
    await kvDelete(REFRESH_KEY);
  }

  /**
   * Trade the refresh token for new tokens. One at a time per device: the server treats
   * a refresh token used twice as stolen, so two tabs racing would sign this phone out.
   */
  private refresh(): Promise<void> {
    if (!this.refreshing) {
      const run = async () => {
        const token = await kvGet<string>(REFRESH_KEY);
        if (!token) throw new SignedOutError();
        const res = await this.raw('POST', '/v1/auth/refresh', { refresh_token: token });
        const parsed = await ServerClient.parse(res);
        if (res.status === 401) {
          await this.forgetTokens();
          throw new SignedOutError();
        }
        if (!res.ok) throw new HttpError(res.status, parsed);
        await this.storeTokens(parsed as unknown as TokenResponse);
      };
      const locks = (globalThis.navigator as { locks?: LockManagerLike } | undefined)?.locks;
      this.refreshing = (locks ? locks.request('trailmedic-auth-refresh', run) : run()).finally(() => {
        this.refreshing = null;
      });
    }
    return this.refreshing;
  }

  private async accessToken(): Promise<string> {
    if (!this.access || Date.now() >= this.access.expiresAt) await this.refresh();
    if (!this.access) throw new SignedOutError();
    return this.access.token;
  }

  /** Authenticated call. Refreshes once on 401. Returns status and parsed body. */
  async authed(method: string, path: string, body?: unknown): Promise<{ status: number; body: Record<string, unknown> }> {
    let res = await this.raw(method, path, body, await this.accessToken());
    if (res.status === 401) {
      this.access = null;
      res = await this.raw(method, path, body, await this.accessToken());
      if (res.status === 401) {
        await this.forgetTokens();
        throw new SignedOutError();
      }
    }
    return { status: res.status, body: await ServerClient.parse(res) };
  }
}
