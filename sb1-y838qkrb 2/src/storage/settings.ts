// Small settings kept on the phone.

import { kvGet, kvSet } from './db';

export interface SyncSettings {
  /** Off by default. When off, nothing leaves the phone. */
  enabled: boolean;
  /** Set after a successful passkey sign-in. */
  accountId?: string;
  lastSyncAt?: number;
  lastError?: string;
}

const KEY = 'sync_settings';

export async function getSyncSettings(): Promise<SyncSettings> {
  return (await kvGet<SyncSettings>(KEY)) ?? { enabled: false };
}

export async function updateSyncSettings(patch: Partial<SyncSettings>): Promise<SyncSettings> {
  const next = { ...(await getSyncSettings()), ...patch };
  await kvSet(KEY, next);
  return next;
}
