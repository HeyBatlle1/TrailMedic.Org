// One step from the engine's View, with big one-handed controls. Everything shown here
// comes from `view.current`; this component adds no medical words of its own.

import React, { useEffect, useRef, useState } from 'react';
import { BookOpen, CheckCircle2, HelpCircle, ShieldAlert, SkipForward, User } from 'lucide-react';
import type { CurrentView, EngineEvent } from '../engine/types';
import { EVACUATE_LABEL, EVACUATE_STYLE, KIND_LABEL, LEVEL_LABEL, unitLabel } from '../engine/labels';

const BIG = 'w-full min-h-[64px] rounded-xl px-4 py-4 text-lg font-bold text-left shadow-lg transition active:scale-[0.98] focus:outline-none focus:ring-4 disabled:opacity-50';

export const StepBadges: React.FC<{ level: CurrentView['level']; review: CurrentView['review'] }> = ({ level, review }) => (
  <div className="flex flex-wrap gap-2">
    <span className="inline-flex items-center rounded-md bg-gray-700 px-2 py-1 text-xs font-semibold text-gray-200" data-testid="level">
      <User size={12} className="mr-1" />
      {LEVEL_LABEL[level]}
    </span>
    {review === 'unreviewed' && (
      <span className="inline-flex items-center rounded-md bg-amber-900/70 px-2 py-1 text-xs font-semibold text-amber-200" data-testid="unreviewed">
        <ShieldAlert size={12} className="mr-1" />
        Not yet clinically reviewed
      </span>
    )}
  </div>
);

export const Citations: React.FC<{ cite: { source: string; title?: string; locator: string }[] }> = ({ cite }) => (
  <div className="mt-4 border-t border-gray-700 pt-3" data-testid="citations">
    <p className="mb-1 flex items-center text-xs font-semibold uppercase tracking-wide text-gray-400">
      <BookOpen size={12} className="mr-1" />
      {cite.length === 1 ? 'Source' : 'Sources'}
    </p>
    <ul className="space-y-1">
      {cite.map((c, i) => (
        <li key={`${c.source}-${i}`} className="text-xs leading-snug text-gray-400">
          <span className="text-gray-300">{c.title ?? c.source}</span>
          {c.locator ? <span>: {c.locator}</span> : null}
        </li>
      ))}
    </ul>
  </div>
);

interface Props {
  current: CurrentView;
  onEvent: (ev: EngineEvent) => void;
  busy?: boolean;
  /** Shown under a measure input (e.g. the engine refused the number). */
  measureError?: string | null;
}

const StepCard: React.FC<Props> = ({ current, onEvent, busy = false, measureError }) => {
  const [value, setValue] = useState('');
  const headingRef = useRef<HTMLHeadingElement>(null);

  // New step: clear the number box and move focus to the step text (screen readers, keyboards).
  useEffect(() => {
    setValue('');
    headingRef.current?.focus();
  }, [current.node, current.visit]);

  const submitMeasure = (e: React.FormEvent) => {
    e.preventDefault();
    const n = Number(value.replace(',', '.'));
    if (value.trim() === '' || !Number.isFinite(n)) return;
    onEvent({ type: 'measure', node: current.node, value: n });
  };

  return (
    <section className="rounded-xl border-2 border-gray-600 bg-gray-800 p-4 shadow-xl" data-testid="step" data-kind={current.kind} data-node={current.node}>
      <div className="mb-2 flex items-center justify-between gap-2">
        <p className="text-sm font-semibold text-green-400">{current.protocol_title}</p>
        <span className="shrink-0 rounded bg-gray-900 px-2 py-0.5 text-xs font-bold uppercase tracking-wide text-gray-300">
          {KIND_LABEL[current.kind]}
          {current.max_visits ? ` · check ${current.visit} of ${current.max_visits}` : ''}
        </span>
      </div>

      <h2 ref={headingRef} tabIndex={-1} className="mb-3 text-xl font-bold leading-snug text-white outline-none" data-testid="step-text">
        {current.text}
      </h2>

      <StepBadges level={current.level} review={current.review} />

      {current.kind === 'outcome' && current.evacuate && (
        <div className={`mt-4 rounded-lg border-2 px-4 py-3 text-lg font-extrabold uppercase tracking-wide ${EVACUATE_STYLE[current.evacuate]}`} data-testid="outcome-evacuate">
          {EVACUATE_LABEL[current.evacuate]}
        </div>
      )}

      <div className="mt-5 space-y-3">
        {current.kind === 'question' &&
          current.answers.map((a) => (
            <button
              key={a.value}
              type="button"
              disabled={busy}
              onClick={() => onEvent({ type: 'answer', node: current.node, value: a.value })}
              className={
                a.value === 'unsure'
                  ? `${BIG} border-2 border-dashed border-gray-500 bg-gray-900 text-gray-200 focus:ring-gray-500`
                  : `${BIG} border-2 border-gray-500 bg-gray-700 text-white hover:bg-gray-600 focus:ring-green-600`
              }
              data-testid={`answer-${a.value}`}
            >
              {a.value === 'unsure' && <HelpCircle size={20} className="mr-2 inline-block align-[-3px]" />}
              {a.label}
            </button>
          ))}

        {current.kind === 'measure' && (
          <form onSubmit={submitMeasure} className="space-y-3">
            <label htmlFor="measure" className="block text-sm font-medium text-gray-300">
              Number ({unitLabel(current.unit)})
            </label>
            <div className="flex items-stretch gap-2">
              <input
                id="measure"
                inputMode="decimal"
                autoComplete="off"
                value={value}
                onChange={(e) => setValue(e.target.value)}
                className="min-h-[64px] w-full rounded-xl border-2 border-gray-500 bg-gray-900 px-4 text-2xl font-bold text-white focus:outline-none focus:ring-4 focus:ring-green-600"
                data-testid="measure-input"
              />
              <span className="flex items-center text-sm text-gray-300">{unitLabel(current.unit)}</span>
            </div>
            {measureError && <p className="text-sm text-red-300">{measureError}</p>}
            <button type="submit" disabled={busy || value.trim() === ''} className={`${BIG} bg-green-700 text-white hover:bg-green-600 focus:ring-green-600`} data-testid="measure-submit">
              Enter
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={() => onEvent({ type: 'skip', node: current.node })}
              className={`${BIG} border-2 border-dashed border-gray-500 bg-gray-900 text-gray-200 focus:ring-gray-500`}
              data-testid="skip"
            >
              <HelpCircle size={20} className="mr-2 inline-block align-[-3px]" />
              Can't measure
            </button>
          </form>
        )}

        {current.kind === 'action' && (
          <>
            <button
              type="button"
              disabled={busy}
              onClick={() => onEvent({ type: 'done', node: current.node })}
              className={`${BIG} bg-green-700 text-white hover:bg-green-600 focus:ring-green-600`}
              data-testid="done"
            >
              <CheckCircle2 size={22} className="mr-2 inline-block align-[-4px]" />
              Done
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={() => onEvent({ type: 'skip', node: current.node })}
              className={`${BIG} border-2 border-dashed border-gray-500 bg-gray-900 text-gray-200 focus:ring-gray-500`}
              data-testid="skip"
            >
              <SkipForward size={20} className="mr-2 inline-block align-[-3px]" />
              Can't do this, move on
            </button>
          </>
        )}

        {current.kind === 'outcome' && (
          <button
            type="button"
            disabled={busy}
            onClick={() => onEvent({ type: 'done', node: current.node })}
            className={`${BIG} bg-green-700 text-white hover:bg-green-600 focus:ring-green-600`}
            data-testid="done"
          >
            <CheckCircle2 size={22} className="mr-2 inline-block align-[-4px]" />
            Done
          </button>
        )}
      </div>

      <Citations cite={current.cite} />
    </section>
  );
};

export default StepCard;
