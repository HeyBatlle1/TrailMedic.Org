// One assessment: the engine's current step, then the running summary. The screen is
// rebuilt from the stored event log by the engine (replay), so a resumed session shows
// exactly what the engine decides, never a stored copy that could be stale.

import React, { useCallback, useEffect, useRef, useState } from 'react';
import { useNavigate, useParams } from 'react-router-dom';
import { AlertCircle, CheckCircle2, Clock, Download, Loader, Share2 } from 'lucide-react';
import StepCard from '../components/StepCard';
import Summary, { EvacuateBanner, RedFlags, SeverityBadge } from '../components/Summary';
import ActionButton from '../components/ActionButton';
import EmergencyServices from '../components/EmergencyServices';
import EmergencyLocationTracker from '../components/EmergencyLocationTracker';
import { useEngine } from '../engine/EngineContext';
import { EngineError, type EngineClient } from '../engine/engine';
import { EVACUATE_LABEL, SEVERITY_LABEL } from '../engine/labels';
import type { EngineEvent, View } from '../engine/types';
import type { GeoFix, StoredSession } from '../storage/db';
import { downloadJson, exportSessions, getSession, saveStep, setLocation } from '../storage/sessions';
import type { LocationData } from '../types';

type Load =
  | { status: 'loading' }
  | { status: 'missing' }
  | { status: 'ready'; rec: StoredSession; view: View; engine: EngineClient | null; note?: string };


const TriageResult: React.FC = () => {
  const { id } = useParams<{ id: string }>();
  const navigate = useNavigate();
  const engineState = useEngine();
  const [load, setLoad] = useState<Load>({ status: 'loading' });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [measureError, setMeasureError] = useState<string | null>(null);
  const recRef = useRef<StoredSession | null>(null);

  const { status: engineStatus, engineFor } = engineState;

  useEffect(() => {
    if (!id || engineStatus === 'loading') return;
    let cancelled = false;
    (async () => {
      const rec = await getSession(id);
      if (cancelled) return;
      if (!rec) {
        setLoad({ status: 'missing' });
        return;
      }
      recRef.current = rec;
      const eng = engineStatus === 'ready' ? await engineFor(rec.session.pack_hash) : undefined;
      if (cancelled) return;
      if (!eng) {
        setLoad({
          status: 'ready',
          rec,
          view: rec.view,
          engine: null,
          note: 'This assessment was recorded with protocols this phone no longer has, so it is shown read-only as it was last saved.',
        });
        return;
      }
      try {
        setLoad({ status: 'ready', rec, view: eng.replay(rec.session), engine: eng });
      } catch (e) {
        setLoad({
          status: 'ready',
          rec,
          view: rec.view,
          engine: null,
          note: `This assessment could not be replayed (${e instanceof EngineError ? e.code : 'error'}), so it is shown read-only as it was last saved.`,
        });
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [id, engineStatus, engineFor]);

  const onEvent = useCallback(
    async (ev: EngineEvent) => {
      if (load.status !== 'ready' || !load.engine || busy || !recRef.current) return;
      setBusy(true);
      setError(null);
      setMeasureError(null);
      try {
        const sv = load.engine.apply(recRef.current.session, ev);
        const saved = await saveStep(recRef.current.id, sv);
        recRef.current = saved;
        setLoad({ ...load, rec: saved, view: sv.view });
        window.scrollTo({ top: 0, behavior: 'smooth' });
      } catch (e) {
        if (e instanceof EngineError && e.code === 'stale_node') {
          // A late or double tap: nothing changed. Show the step the engine is on.
          setLoad({ ...load, view: load.engine.replay(recRef.current.session) });
        } else if (e instanceof EngineError && e.code === 'bad_measure') {
          setMeasureError('That number could not be used. Enter it again.');
        } else {
          console.error('step failed', e);
          setError(e instanceof Error ? e.message : String(e));
        }
      } finally {
        setBusy(false);
      }
    },
    [load, busy],
  );

  const attachLocation = useCallback(async (l: LocationData) => {
    const rec = recRef.current;
    if (!rec) return;
    const old = rec.location;
    const better = !old || l.accuracy < old.accuracy_m * 0.75 || l.timestamp - old.at > 10 * 60 * 1000;
    if (!better) return;
    const fix: GeoFix = { lat: l.latitude, lon: l.longitude, accuracy_m: l.accuracy, at: l.timestamp };
    await setLocation(rec.id, fix);
    recRef.current = { ...rec, location: fix, revision: rec.revision + 1 };
  }, []);

  if (load.status === 'loading' || engineStatus === 'loading') {
    return (
      <div className="flex flex-col items-center py-16 text-gray-300">
        <Loader className="mb-3 animate-spin text-green-500" size={40} />
        Loading…
      </div>
    );
  }

  if (load.status === 'missing') {
    return (
      <div className="container mx-auto max-w-lg px-4 py-6">
        <div className="rounded-lg border border-gray-700 bg-gray-800 p-6 text-center">
          <AlertCircle className="mx-auto mb-3 text-yellow-500" size={48} />
          <h2 className="mb-2 text-xl font-bold text-white">Assessment Not Found</h2>
          <p className="mb-4 text-gray-300">The requested assessment could not be found.</p>
          <ActionButton label="Go Back Home" onClick={() => navigate('/')} variant="secondary" fullWidth />
        </div>
      </div>
    );
  }

  const { view, rec } = load;
  const protocolTitle = (pid: string) =>
    (engineState.status === 'ready' && engineState.pack.pack.protocol.find((p) => p.id === pid)?.title) || pid.replace(/_/g, ' ');
  const share = async () => {
    const lines = [
      `TrailMedic assessment, ${new Date(rec.created_at).toLocaleString()}`,
      `Severity: ${SEVERITY_LABEL[view.severity_level]}`,
      view.evacuate ? `Evacuation: ${EVACUATE_LABEL[view.evacuate]}` : '',
      ...view.red_flags.map((f) => `Red flag: ${f}`),
      rec.location ? `Location: ${rec.location.lat.toFixed(6)}, ${rec.location.lon.toFixed(6)} (±${Math.round(rec.location.accuracy_m)} m)` : '',
    ].filter(Boolean);
    const text = lines.join('\n');
    try {
      if (navigator.share) await navigator.share({ title: 'TrailMedic assessment', text });
      else await navigator.clipboard.writeText(text);
    } catch {
      // the person closed the share sheet
    }
  };

  return (
    <div className="container mx-auto max-w-lg px-4 py-6">
      <div className="mb-4 space-y-3">
        <div className="flex items-center justify-between">
          <div className="flex items-center text-xs text-gray-400">
            <Clock size={14} className="mr-1" />
            {new Date(rec.created_at).toLocaleString()}
          </div>
          <SeverityBadge severity={view.severity_level} />
        </div>
        <EvacuateBanner evacuate={view.evacuate} />
        <RedFlags flags={view.red_flags} />
      </div>

      {load.note && (
        <div className="mb-4 rounded-lg border border-yellow-700 bg-yellow-900/30 p-3 text-sm text-yellow-200" role="status">
          {load.note}
        </div>
      )}
      {error && (
        <div className="mb-4 rounded-lg border border-red-800 bg-red-900/30 p-3 text-sm text-red-300" role="alert">
          {error}
        </div>
      )}

      {view.current && load.engine ? (
        <>
          <StepCard current={view.current} onEvent={onEvent} busy={busy} measureError={measureError} />
          {view.pending_protocols.length > 0 && (
            <p className="mt-3 text-sm text-gray-400" data-testid="pending">
              Coming up after this: {view.pending_protocols.map(protocolTitle).join(', ')}
            </p>
          )}
        </>
      ) : view.done ? (
        <div className="rounded-xl border-2 border-green-700 bg-green-900/30 p-4 text-center" data-testid="complete">
          <CheckCircle2 className="mx-auto mb-2 text-green-400" size={36} />
          <h2 className="text-xl font-bold text-white">Assessment complete</h2>
          <p className="mt-1 text-sm text-gray-300">Every protocol that applied has finished. The summary below is what it found.</p>
        </div>
      ) : null}

      <div className="mt-6">
        <Summary view={view} />
      </div>

      <div className="mt-6 space-y-3">
        <EmergencyServices />
        <div className="flex space-x-3">
          <ActionButton label="Share" onClick={share} icon={<Share2 size={18} />} variant="secondary" fullWidth />
          <ActionButton
            label="Export JSON"
            onClick={() => downloadJson(`trailmedic-${rec.id}.json`, exportSessions([rec]))}
            icon={<Download size={18} />}
            variant="secondary"
            fullWidth
          />
        </div>
      </div>

      <div className="mt-6">
        <EmergencyLocationTracker onLocationUpdate={attachLocation} autoTrack={!view.done} />
      </div>

      <div className="mt-8 border-t border-gray-700 pt-4">
        <p className="text-center text-xs text-gray-500 mb-2">
          REMINDER: This is not professional medical advice.
        </p>
        <p className="text-center text-xs text-red-500 font-bold">
          Seek professional medical help as soon as possible.
        </p>
      </div>
    </div>
  );
};

export default TriageResult;
