// Field guides, rendered from the signed protocol pack the engine runs. Same text, same
// citations, same review status as the live assessment: there is no second copy of the
// medical content to drift out of date.

import React, { useMemo, useState } from 'react';
import { Link } from 'react-router-dom';
import { AlertTriangle, BookOpen, ChevronDown, ChevronUp, Loader, Play, Search } from 'lucide-react';
import { useEngine } from '../engine/EngineContext';
import { EVACUATE_LABEL, KIND_LABEL, SEVERITY_LABEL, unitLabel } from '../engine/labels';
import { fromMilli, protocolMaxEvacuate, protocolMaxSeverity, sortedProtocols, type PackProtocol, type PackSource } from '../engine/pack';
import { Citations, StepBadges } from '../components/StepCard';
import type { Severity } from '../engine/types';

const CARD: Record<Severity, string> = {
  critical: 'from-red-900 to-red-700 border-red-500',
  serious: 'from-orange-900 to-orange-700 border-orange-500',
  moderate: 'from-yellow-900 to-yellow-700 border-yellow-500',
  minor: 'from-blue-900 to-blue-700 border-blue-500',
};

const ProtocolGuide: React.FC<{ protocol: PackProtocol; sources: Map<string, PackSource>; open: boolean; onToggle: () => void }> = ({
  protocol,
  sources,
  open,
  onToggle,
}) => {
  const severity = protocolMaxSeverity(protocol);
  const evac = protocolMaxEvacuate(protocol);
  const stepNo = new Map(protocol.node.map((n, i) => [n.id, i + 1]));
  const trigger = protocol.triggers?.[0];

  return (
    <div className={`rounded-xl border-2 bg-gradient-to-br p-5 shadow-xl ${CARD[severity]}`} data-testid={`guide-${protocol.id}`}>
      <button type="button" onClick={onToggle} className="flex w-full items-start justify-between text-left" aria-expanded={open}>
        <div className="flex items-center space-x-3">
          <div className="rounded-lg bg-black/30 p-2">
            <BookOpen className="h-5 w-5" />
          </div>
          <div>
            <h3 className="text-lg font-bold leading-tight text-white">{protocol.title}</h3>
            <p className="text-sm text-gray-300">
              {protocol.node.length} steps{evac ? ` · up to: ${EVACUATE_LABEL[evac]}` : ''}
            </p>
          </div>
        </div>
        <div className="flex flex-col items-end space-y-1">
          <span className="rounded bg-black/50 px-2 py-1 text-xs font-bold text-white">{SEVERITY_LABEL[severity]}</span>
          {open ? <ChevronUp size={18} /> : <ChevronDown size={18} />}
        </div>
      </button>

      {open && (
        <div className="mt-4 space-y-3">
          {trigger && (
            <Link
              to={`/triage/new?tag=${encodeURIComponent(trigger)}`}
              className="flex min-h-[52px] items-center justify-center rounded-lg bg-red-700 px-4 font-bold text-white hover:bg-red-600"
            >
              <Play size={18} className="mr-2" />
              Start an assessment for this
            </Link>
          )}
          <ol className="space-y-3">
            {protocol.node.map((n, i) => (
              <li key={n.id} id={`${protocol.id}-${n.id}`} className="rounded-lg bg-black/25 p-4">
                <p className="mb-1 text-xs font-bold uppercase tracking-wide text-gray-300">
                  Step {i + 1} · {KIND_LABEL[n.kind]}
                  {n.recheck && n.max_visits ? ` · repeat up to ${n.max_visits} times` : ''}
                </p>
                <p className="mb-2 text-gray-100">{n.text}</p>
                {n.level && n.review && <StepBadges level={n.level} review={n.review} />}
                {n.kind === 'question' && (
                  <ul className="mt-2 space-y-1 text-sm">
                    {(n.answer ?? []).map((a) => (
                      <li key={a.value} className="text-gray-200">
                        <span className="font-semibold">{a.label}</span>
                        <span className="text-gray-400"> → step {stepNo.get(a.next)}</span>
                        {a.red_flag && <span className="ml-1 text-red-300">({a.red_flag})</span>}
                      </li>
                    ))}
                  </ul>
                )}
                {n.kind === 'measure' && (
                  <ul className="mt-2 space-y-1 text-sm">
                    {(n.range ?? []).map((r, j) => (
                      <li key={j} className="text-gray-200">
                        <span className="font-semibold">
                          {r.label ??
                            (r.min_milli !== undefined && r.max_milli !== undefined
                              ? `${fromMilli(r.min_milli)} to ${fromMilli(r.max_milli)}`
                              : r.min_milli !== undefined
                                ? `${fromMilli(r.min_milli)} or more`
                                : r.max_milli !== undefined
                                  ? `${fromMilli(r.max_milli)} or less`
                                  : 'Any other number')}{' '}
                          {unitLabel(n.unit)}
                        </span>
                        <span className="text-gray-400"> → step {stepNo.get(r.next)}</span>
                      </li>
                    ))}
                  </ul>
                )}
                {n.kind === 'action' && n.next && <p className="mt-2 text-sm text-gray-400">Then → step {stepNo.get(n.next)}</p>}
                {n.kind === 'outcome' && n.evacuate && <p className="mt-2 text-sm font-bold uppercase text-white">{EVACUATE_LABEL[n.evacuate]}</p>}
                {n.cite && n.cite.length > 0 && (
                  <Citations cite={n.cite.map((c) => ({ source: c.source, title: sources.get(c.source)?.title, locator: c.locator }))} />
                )}
              </li>
            ))}
          </ol>
        </div>
      )}
    </div>
  );
};

const Guides: React.FC = () => {
  const engine = useEngine();
  const [searchTerm, setSearchTerm] = useState('');
  const [open, setOpen] = useState<string | null>(null);

  const protocols = useMemo(() => (engine.status === 'ready' ? sortedProtocols(engine.pack.pack) : []), [engine]);
  const sources = useMemo(
    () => new Map((engine.status === 'ready' ? engine.pack.pack.source : []).map((s) => [s.id, s])),
    [engine],
  );

  const term = searchTerm.trim().toLowerCase();
  const shown = term
    ? protocols.filter((p) => p.title.toLowerCase().includes(term) || p.node.some((n) => n.text.toLowerCase().includes(term)))
    : protocols;

  return (
    <div className="container mx-auto max-w-4xl px-4 py-6">
      <div className="mb-6 flex items-center">
        <BookOpen className="mr-3 text-green-500" size={28} />
        <h2 className="text-3xl font-bold text-white">Medical Field Guides</h2>
      </div>

      <p className="mb-4 text-sm text-gray-300">
        These are the same protocols the assessment runs, step by step, with their sources.
      </p>

      <div className="relative mb-6">
        <div className="pointer-events-none absolute inset-y-0 left-0 flex items-center pl-3">
          <Search className="text-gray-400" size={20} />
        </div>
        <input
          type="text"
          value={searchTerm}
          onChange={(e) => setSearchTerm(e.target.value)}
          className="w-full rounded-lg border border-gray-600 bg-gray-800 py-3 pl-10 pr-4 text-white focus:border-transparent focus:outline-none focus:ring-2 focus:ring-green-500"
          placeholder="Search medical procedures, symptoms, treatments..."
        />
      </div>

      {engine.status === 'loading' && (
        <div className="flex justify-center py-12">
          <Loader className="animate-spin text-green-500" size={40} />
        </div>
      )}
      {engine.status === 'error' && (
        <div className="rounded-lg border border-red-800 bg-red-900/30 p-4 text-red-300" role="alert">
          The protocols could not be loaded: {engine.error}
        </div>
      )}

      {engine.status === 'ready' &&
        (shown.length === 0 ? (
          <div className="rounded-lg border border-gray-700 bg-gray-800 p-8 text-center">
            <AlertTriangle className="mx-auto mb-4 text-yellow-500" size={48} />
            <p className="mb-2 text-lg text-gray-300">No guides found</p>
            <p className="text-sm text-gray-400">Try other search words</p>
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-6">
            {shown.map((p) => (
              <ProtocolGuide key={p.id} protocol={p} sources={sources} open={open === p.id || (term !== '' && shown.length === 1)} onToggle={() => setOpen(open === p.id ? null : p.id)} />
            ))}
          </div>
        ))}

      <div className="mt-12 bg-gray-800 border border-gray-700 rounded-lg p-6 text-center">
        <AlertTriangle className="text-red-500 mx-auto mb-3" size={32} />
        <h3 className="text-lg font-bold text-white mb-2">Medical Disclaimer</h3>
        <p className="text-gray-300 text-sm leading-relaxed">
          These guides are for emergency wilderness situations only where professional medical care is unavailable.
          They do not replace proper medical training or professional medical advice. Always seek qualified medical
          assistance when available. Misuse of this information could result in serious injury or death.
        </p>
      </div>
    </div>
  );
};

export default Guides;
