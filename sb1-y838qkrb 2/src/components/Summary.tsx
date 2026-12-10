// The running summary of a session, straight from the engine's View: severity,
// evacuation, red flags, the action lists and the trail of what was answered.

import React, { useState } from 'react';
import { AlertTriangle, ChevronDown, ChevronUp, ListChecks } from 'lucide-react';
import type { View } from '../engine/types';
import { EVACUATE_LABEL, EVACUATE_STYLE, SEVERITY_BADGE, SEVERITY_LABEL, severityVariant } from '../engine/labels';
import TriageCard from './TriageCard';

export const SeverityBadge: React.FC<{ severity: View['severity_level'] }> = ({ severity }) => (
  <span className={`rounded px-2 py-1 text-xs font-bold ${SEVERITY_BADGE[severity]}`} data-testid="severity">
    {SEVERITY_LABEL[severity]}
  </span>
);

export const EvacuateBanner: React.FC<{ evacuate: View['evacuate'] }> = ({ evacuate }) =>
  evacuate ? (
    <div className={`rounded-lg border-2 px-4 py-3 text-center text-lg font-extrabold uppercase tracking-wide ${EVACUATE_STYLE[evacuate]}`} data-testid="evacuate">
      {EVACUATE_LABEL[evacuate]}
    </div>
  ) : null;

export const RedFlags: React.FC<{ flags: string[] }> = ({ flags }) =>
  flags.length ? (
    <div className="rounded-lg border-2 border-red-600 bg-red-950/60 p-3" data-testid="red-flags">
      <p className="mb-1 flex items-center text-sm font-bold uppercase tracking-wide text-red-300">
        <AlertTriangle size={16} className="mr-1" />
        Red flags
      </p>
      <ul className="list-disc space-y-1 pl-5 text-sm text-red-100">
        {flags.map((f) => (
          <li key={f}>{f}</li>
        ))}
      </ul>
    </div>
  ) : null;

const Trail: React.FC<{ trail: View['trail'] }> = ({ trail }) => {
  const [open, setOpen] = useState(false);
  if (!trail.length) return null;
  return (
    <div className="rounded-lg border border-gray-700 bg-gray-800 p-3">
      <button type="button" onClick={() => setOpen((o) => !o)} className="flex w-full items-center justify-between py-2 text-left font-bold text-white" aria-expanded={open}>
        <span className="flex items-center">
          <ListChecks size={18} className="mr-2 text-green-400" />
          What happened so far ({trail.length})
        </span>
        {open ? <ChevronUp size={18} /> : <ChevronDown size={18} />}
      </button>
      {open && (
        <ol className="mt-2 space-y-2" data-testid="trail">
          {trail.map((t, i) => (
            <li key={`${t.node}-${i}`} className="rounded bg-gray-900 p-2 text-sm">
              <p className="text-gray-300">{t.text}</p>
              <p className="mt-1 font-semibold text-green-300">{t.event === 'visit_limit' ? `Moved on: ${t.outcome}` : t.outcome}</p>
            </li>
          ))}
        </ol>
      )}
    </div>
  );
};

const Summary: React.FC<{ view: View; showLists?: boolean }> = ({ view, showLists = true }) => (
  <div className="space-y-4" data-testid="summary">
    <div className="flex items-center justify-between">
      <h3 className="text-xl font-bold text-white">Summary</h3>
      <SeverityBadge severity={view.severity_level} />
    </div>
    <EvacuateBanner evacuate={view.evacuate} />
    <RedFlags flags={view.red_flags} />
    {showLists && view.immediate_actions.length > 0 && (
      <TriageCard title="Immediate Actions Required" content={view.immediate_actions.join('\n\n')} severity={severityVariant(view.severity_level)} />
    )}
    {showLists && view.assessment_steps.length > 0 && (
      <TriageCard title="Assessment Steps" content={view.assessment_steps.join('\n\n')} severity="medium" />
    )}
    {showLists && view.next_steps.length > 0 && <TriageCard title="Next Steps" content={view.next_steps.join('\n\n')} severity="low" />}
    <Trail trail={view.trail} />
  </div>
);

export default Summary;
