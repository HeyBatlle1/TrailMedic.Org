import React, { useEffect, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { ArrowRight, Clock, Download, Trash2 } from 'lucide-react';
import { useAppContext } from '../context/AppContext';
import { useSync } from '../sync/SyncContext';
import ActionButton from '../components/ActionButton';
import { SeverityBadge } from '../components/Summary';
import { EVACUATE_LABEL } from '../engine/labels';
import type { StoredSession } from '../storage/db';
import { deleteSession, downloadJson, exportSessions, listSessions } from '../storage/sessions';
import { deleteLegacyAssessments, legacyAssessmentCount, legacyAssessments } from '../storage/legacy';

function title(s: StoredSession): string {
  const start = s.session.events[0];
  const mechanism = start && start.type === 'start' ? start.intake.mechanism : null;
  if (mechanism) return mechanism;
  const protocols = Array.from(new Set(s.view.trail.map((t) => t.protocol))).filter((p) => p !== 'primary_survey');
  return protocols.length ? protocols.map((p) => p.replace(/_/g, ' ')).join(', ') : 'Emergency assessment';
}

const History: React.FC = () => {
  const navigate = useNavigate();
  const { dataVersion } = useAppContext();
  const { tombstones } = useSync();
  const [sessions, setSessions] = useState<StoredSession[] | null>(null);
  const [legacyCount, setLegacyCount] = useState(() => legacyAssessmentCount());

  useEffect(() => {
    listSessions().then(setSessions, (e) => {
      console.error(e);
      setSessions([]);
    });
  }, [dataVersion]);

  const remove = async (s: StoredSession) => {
    if (!window.confirm('Delete this assessment from this phone' + (tombstones ? ' and from your synced devices' : '') + '?')) return;
    await deleteSession(s.id, tombstones);
  };

  return (
    <div className="container mx-auto max-w-lg px-4 py-6">
      <div className="mb-6 flex items-center justify-between">
        <h2 className="text-2xl font-bold text-white">Assessment History</h2>
        {sessions && sessions.length > 0 && (
          <button
            type="button"
            onClick={() => downloadJson(`trailmedic-sessions-${new Date().toISOString().slice(0, 10)}.json`, exportSessions(sessions))}
            className="flex min-h-[44px] items-center rounded-lg bg-gray-700 px-3 text-sm font-bold text-white hover:bg-gray-600"
          >
            <Download size={16} className="mr-1" />
            Export all
          </button>
        )}
      </div>

      {sessions === null ? null : sessions.length === 0 ? (
        <div className="rounded-lg border border-gray-700 bg-gray-800 p-8 text-center">
          <p className="mb-2 text-gray-300">No assessment history found</p>
          <p className="text-sm text-gray-400">Previous emergency assessments will appear here</p>
        </div>
      ) : (
        <div className="space-y-4">
          {sessions.map((s) => (
            <div key={s.id} className="flex items-center rounded-lg border border-gray-700 bg-gray-800 p-4">
              <button type="button" onClick={() => navigate(`/triage/${s.id}`)} className="flex min-h-[56px] flex-grow items-center text-left">
                <div className="flex-grow">
                  <p className="truncate font-medium capitalize text-white">{title(s)}</p>
                  <div className="mt-1 flex items-center text-xs text-gray-400">
                    <Clock size={12} className="mr-1" />
                    {new Date(s.created_at).toLocaleString()}
                  </div>
                  <div className="mt-2 flex flex-wrap items-center gap-2">
                    <SeverityBadge severity={s.view.severity_level} />
                    {s.view.evacuate && <span className="text-xs font-semibold text-gray-300">{EVACUATE_LABEL[s.view.evacuate]}</span>}
                    <span className={`rounded px-2 py-0.5 text-xs font-bold ${s.view.done ? 'bg-blue-900 text-blue-300' : 'bg-yellow-900 text-yellow-300'}`}>
                      {s.view.done ? 'Completed' : 'In progress: resume'}
                    </span>
                  </div>
                </div>
                <ArrowRight size={20} className="ml-2 text-gray-500" />
              </button>
              <button type="button" onClick={() => remove(s)} className="ml-2 p-3 text-gray-500 hover:text-red-500" aria-label="Delete assessment">
                <Trash2 size={18} />
              </button>
            </div>
          ))}
        </div>
      )}

      {legacyCount > 0 && (
        <div className="mt-8 rounded-lg border border-gray-700 bg-gray-800 p-4">
          <h3 className="mb-1 font-bold text-white">Older assessments</h3>
          <p className="mb-3 text-sm text-gray-300">
            {legacyCount} assessment{legacyCount === 1 ? '' : 's'} from the previous version of TrailMedic {legacyCount === 1 ? 'is' : 'are'} stored on
            this phone. {legacyCount === 1 ? 'It was' : 'They were'} not made with the current cited protocols, so {legacyCount === 1 ? 'it is' : 'they are'} not shown as guidance.
            You can keep a copy or delete {legacyCount === 1 ? 'it' : 'them'}.
          </p>
          <div className="flex space-x-3">
            <ActionButton label="Export" onClick={() => downloadJson('trailmedic-older-assessments.json', legacyAssessments())} icon={<Download size={16} />} variant="secondary" fullWidth />
            <ActionButton
              label="Delete"
              onClick={() => {
                if (window.confirm('Delete the older assessments from this phone?')) {
                  deleteLegacyAssessments();
                  setLegacyCount(0);
                }
              }}
              icon={<Trash2 size={16} />}
              variant="secondary"
              fullWidth
            />
          </div>
        </div>
      )}
    </div>
  );
};

export default History;
