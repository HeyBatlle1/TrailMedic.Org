import React from 'react';
import { Cloud, CloudOff, KeyRound, Loader, LogOut, RefreshCw, Trash2 } from 'lucide-react';
import ActionButton from '../components/ActionButton';
import { useSync } from '../sync/SyncContext';
import { useEngine } from '../engine/EngineContext';

const Settings: React.FC = () => {
  const sync = useSync();
  const engine = useEngine();
  const on = sync.settings.enabled && sync.signedIn;

  return (
    <div className="container mx-auto max-w-lg space-y-6 px-4 py-6">
      <h2 className="text-2xl font-bold text-white">Settings</h2>

      <section className="rounded-lg border border-gray-700 bg-gray-800 p-4" data-testid="sync-settings">
        <h3 className="mb-2 flex items-center text-lg font-bold text-white">
          {on ? <Cloud className="mr-2 text-green-400" size={20} /> : <CloudOff className="mr-2 text-gray-400" size={20} />}
          Backup and sync: {on ? 'ON' : 'OFF'}
        </h3>

        <div className="space-y-2 text-sm leading-relaxed text-gray-300">
          <p>
            <strong className="text-white">While this is off, nothing leaves this phone.</strong> Assessments, the protocols and your contacts all stay
            here, and the assessment works with no signal and no account.
          </p>
          <p>
            <strong className="text-white">If you turn it on</strong>, this phone sends to the TrailMedic server
            {sync.serverUrl ? (
              <>
                {' '}
                (<span className="break-all font-mono text-xs">{sync.serverUrl}</span>)
              </>
            ) : null}
            : every saved assessment (each answer you tapped, the steps and summary that were shown, the text you typed under "What happened", and the GPS
            location if one was saved with it) and your emergency contacts. They are copied to your other phones that sign in with the same passkey.
          </p>
          <p>
            The server stores them encrypted, but it can decrypt them in order to sync them, so this is not end-to-end encryption. Your account is a
            passkey only: no email, no password, no name. Deleting an assessment here also deletes it on the server.
          </p>
        </div>

        {!sync.available ? (
          <p className="mt-4 rounded bg-gray-900 p-3 text-sm text-gray-400">Sync is not available in this version of the app.</p>
        ) : !sync.passkeys ? (
          <p className="mt-4 rounded bg-gray-900 p-3 text-sm text-gray-400">This browser does not support passkeys, so sync cannot be turned on here.</p>
        ) : !sync.signedIn ? (
          <div className="mt-4 space-y-3">
            <ActionButton label="Turn on: create an account with a passkey" onClick={() => void sync.createAccount()} icon={<KeyRound size={18} />} variant="primary" fullWidth disabled={sync.busy} />
            <ActionButton label="Turn on: sign in with an existing passkey" onClick={() => void sync.signIn()} icon={<KeyRound size={18} />} variant="secondary" fullWidth disabled={sync.busy} />
          </div>
        ) : (
          <div className="mt-4 space-y-3">
            <label className="flex min-h-[56px] items-center justify-between rounded-lg bg-gray-900 px-4">
              <span className="font-bold text-white">Send my data to the server</span>
              <input
                type="checkbox"
                className="h-7 w-7"
                checked={sync.settings.enabled}
                onChange={(e) => void sync.setEnabled(e.target.checked)}
                data-testid="sync-toggle"
              />
            </label>
            {on && (
              <ActionButton
                label={sync.busy ? 'Syncing…' : 'Sync now'}
                onClick={() => void sync.syncNow()}
                icon={sync.busy ? <Loader className="animate-spin" size={18} /> : <RefreshCw size={18} />}
                variant="secondary"
                fullWidth
                disabled={sync.busy}
              />
            )}
            <ActionButton label="Sign out on this phone" onClick={() => void sync.signOut()} icon={<LogOut size={18} />} variant="secondary" fullWidth />
            <ActionButton
              label="Delete my account and everything on the server"
              onClick={() => {
                if (window.confirm('Delete your TrailMedic account and everything stored on the server? What is on this phone stays.')) void sync.deleteAccount();
              }}
              icon={<Trash2 size={18} />}
              variant="danger"
              fullWidth
              disabled={sync.busy}
            />
          </div>
        )}

        {sync.settings.lastSyncAt && <p className="mt-3 text-xs text-gray-400">Last synced {new Date(sync.settings.lastSyncAt).toLocaleString()}</p>}
        {sync.settings.lastError && (
          <p className="mt-2 text-xs text-red-300" role="alert">
            Last problem: {sync.settings.lastError}
          </p>
        )}
      </section>

      <section className="rounded-lg border border-gray-700 bg-gray-800 p-4 text-sm text-gray-300">
        <h3 className="mb-2 text-lg font-bold text-white">Protocols</h3>
        {engine.status === 'ready' ? (
          <>
            <p>
              {engine.pack.pack.protocol.length} protocols, signed and checked on this phone before use.
            </p>
            <p className="mt-1 break-all font-mono text-xs text-gray-400">Pack {engine.engine.packHash}</p>
            {engine.source === 'stored' && (
              <p className="mt-2 text-yellow-300">Using the last good protocol pack saved on this phone ({engine.shippedError}).</p>
            )}
            <p className="mt-2" data-testid="review-count">
              {(() => {
                const nodes = engine.pack.pack.protocol.flatMap((p) => p.node);
                const reviewed = nodes.filter((n) => n.review === 'reviewed').length;
                return `${reviewed} of ${nodes.length} steps have been reviewed by a clinician. Each step shows whether it has, who it is written for and where it comes from.`;
              })()}
            </p>
          </>
        ) : engine.status === 'error' ? (
          <p className="text-red-300">{engine.error}</p>
        ) : (
          <p>Loading…</p>
        )}
      </section>
    </div>
  );
};

export default Settings;
