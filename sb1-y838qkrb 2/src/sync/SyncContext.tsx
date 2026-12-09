import React, { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { ServerClient, SERVER_URL, SignedOutError } from './api';
import { createAccount, passkeysSupported, signIn } from './passkey';
import { resetSyncState, syncOnce } from './sync';
import { getSyncSettings, updateSyncSettings, type SyncSettings } from '../storage/settings';
import { notifyLocalChange, onLocalChange } from '../storage/sessions';

export interface SyncState {
  /** False when this build has no server configured (VITE_TM_SERVER_URL). */
  available: boolean;
  serverUrl: string;
  passkeys: boolean;
  settings: SyncSettings;
  signedIn: boolean;
  busy: boolean;
  /** Turning sync on or off. Turning it on needs an account. */
  setEnabled: (on: boolean) => Promise<void>;
  createAccount: () => Promise<void>;
  signIn: () => Promise<void>;
  signOut: () => Promise<void>;
  deleteAccount: () => Promise<void>;
  syncNow: () => Promise<void>;
  /** True when deletes must leave a tombstone for the server. */
  tombstones: boolean;
}

const Ctx = createContext<SyncState | undefined>(undefined);

function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

export const SyncProvider: React.FC<{ children: React.ReactNode; serverUrl?: string; fetchImpl?: typeof fetch }> = ({
  children,
  serverUrl = SERVER_URL,
  fetchImpl,
}) => {
  const client = useMemo(() => (serverUrl ? new ServerClient(serverUrl, fetchImpl) : null), [serverUrl, fetchImpl]);
  const [settings, setSettings] = useState<SyncSettings>({ enabled: false });
  const [signedIn, setSignedIn] = useState(false);
  const [busy, setBusy] = useState(false);
  const running = useRef<Promise<void> | null>(null);

  useEffect(() => {
    (async () => {
      setSettings(await getSyncSettings());
      if (client) setSignedIn(await client.hasRefreshToken());
    })();
  }, [client]);

  const syncNow = useCallback(async () => {
    if (!client) return;
    if (running.current) return running.current;
    const run = (async () => {
      setBusy(true);
      try {
        const report = await syncOnce(client);
        setSettings(await updateSyncSettings({ lastSyncAt: Date.now(), lastError: undefined }));
        if (report.pulled || report.deletedHere) notifyLocalChange();
      } catch (e) {
        if (e instanceof SignedOutError) setSignedIn(false);
        setSettings(await updateSyncSettings({ lastError: message(e) }));
      } finally {
        setBusy(false);
        running.current = null;
      }
    })();
    running.current = run;
    return run;
  }, [client]);

  const active = Boolean(client && settings.enabled && signedIn);

  // Sync triggers, only while sync is on: start, coming back online, local edits, every 5 min.
  useEffect(() => {
    if (!active) return;
    void syncNow();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const soon = () => {
      clearTimeout(timer);
      timer = setTimeout(() => void syncNow(), 3000);
    };
    const off = onLocalChange(soon);
    const online = () => void syncNow();
    window.addEventListener('online', online);
    const every = setInterval(() => void syncNow(), 5 * 60 * 1000);
    return () => {
      off();
      clearTimeout(timer);
      clearInterval(every);
      window.removeEventListener('online', online);
    };
  }, [active, syncNow]);

  const afterSignIn = useCallback(async (accountId: string) => {
    const prev = await getSyncSettings();
    if (prev.accountId && prev.accountId !== accountId) await resetSyncState();
    setSignedIn(true);
    setSettings(await updateSyncSettings({ accountId, enabled: true, lastError: undefined }));
  }, []);

  const value: SyncState = {
    available: Boolean(client),
    serverUrl,
    passkeys: passkeysSupported(),
    settings,
    signedIn,
    busy,
    tombstones: active,
    setEnabled: async (on) => {
      setSettings(await updateSyncSettings({ enabled: on && signedIn }));
    },
    createAccount: async () => {
      if (!client) return;
      setBusy(true);
      try {
        const t = await createAccount(client);
        await afterSignIn(t.account_id);
      } catch (e) {
        setSettings(await updateSyncSettings({ lastError: message(e) }));
      } finally {
        setBusy(false);
      }
    },
    signIn: async () => {
      if (!client) return;
      setBusy(true);
      try {
        const t = await signIn(client);
        await afterSignIn(t.account_id);
      } catch (e) {
        setSettings(await updateSyncSettings({ lastError: message(e) }));
      } finally {
        setBusy(false);
      }
    },
    signOut: async () => {
      if (!client) return;
      try {
        await client.authed('POST', '/v1/auth/logout');
      } catch {
        // signing out locally still works with no signal
      }
      await client.forgetTokens();
      setSignedIn(false);
      setSettings(await updateSyncSettings({ enabled: false }));
    },
    deleteAccount: async () => {
      if (!client) return;
      setBusy(true);
      try {
        const { status } = await client.authed('DELETE', '/v1/account');
        if (status >= 300) throw new Error(`The server refused (HTTP ${status}).`);
        await client.forgetTokens();
        await resetSyncState();
        setSignedIn(false);
        setSettings(await updateSyncSettings({ enabled: false, accountId: undefined, lastSyncAt: undefined }));
      } catch (e) {
        setSettings(await updateSyncSettings({ lastError: message(e) }));
      } finally {
        setBusy(false);
      }
    },
    syncNow,
  };

  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
};

export function useSync(): SyncState {
  const v = useContext(Ctx);
  if (!v) throw new Error('useSync must be used inside SyncProvider');
  return v;
}
