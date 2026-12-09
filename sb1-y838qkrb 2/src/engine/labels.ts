// Display labels for engine values. These name what the engine decided; they never add
// medical content of their own. The pack's own text says what to do.

import type { AgeBand, Evacuate, Level, NodeKind, Severity } from './types';

export const SEVERITY_LABEL: Record<Severity, string> = {
  critical: 'CRITICAL',
  serious: 'SERIOUS',
  moderate: 'MODERATE',
  minor: 'MINOR',
};

export const SEVERITY_BADGE: Record<Severity, string> = {
  critical: 'bg-red-900 text-red-300',
  serious: 'bg-orange-900 text-orange-300',
  moderate: 'bg-yellow-900 text-yellow-300',
  minor: 'bg-blue-900 text-blue-300',
};

/** TriageCard's severity scale. */
export function severityVariant(s: Severity): 'low' | 'medium' | 'high' | 'critical' {
  switch (s) {
    case 'critical':
      return 'critical';
    case 'serious':
      return 'high';
    case 'moderate':
      return 'medium';
    default:
      return 'low';
  }
}

/** The engine's evacuation values: none < self (on their own) < soon < now. */
export const EVACUATE_LABEL: Record<Evacuate, string> = {
  now: 'Evacuate now',
  soon: 'Evacuate soon',
  self: 'Can get out on their own',
  none: 'No evacuation needed',
};

export const EVACUATE_STYLE: Record<Evacuate, string> = {
  now: 'bg-red-700 border-red-400 text-white',
  soon: 'bg-orange-800 border-orange-500 text-white',
  self: 'bg-yellow-900/60 border-yellow-600 text-yellow-100',
  none: 'bg-blue-900/50 border-blue-600 text-blue-100',
};

export const LEVEL_LABEL: Record<Level, string> = {
  lay: 'Anyone can do this',
  trained: 'Needs first-aid training',
  medic: 'Medic level',
};

export const KIND_LABEL: Record<NodeKind, string> = {
  question: 'Question',
  action: 'Do this',
  measure: 'Measure',
  outcome: 'Result',
};

const UNIT_LABEL: Record<string, string> = {
  breaths_per_min: 'breaths per minute',
  beats_per_min: 'beats per minute',
};

export function unitLabel(unit: string | null | undefined): string {
  if (!unit) return '';
  return UNIT_LABEL[unit] ?? unit.replace(/_/g, ' ');
}

export const AGE_BANDS: { value: AgeBand; label: string }[] = [
  { value: 'infant', label: 'Baby (under 1)' },
  { value: 'child', label: 'Child' },
  { value: 'adult', label: 'Adult' },
  { value: 'older_adult', label: 'Older adult' },
];

/**
 * Intake tags (docs/REBUILD-PLAN.md, "Intake tag vocabulary"). Each queues a protocol
 * in the pack; a tag that matches no trigger does nothing, so only these are offered.
 */
export const INTAKE_TAGS: { tag: string; label: string; color: string }[] = [
  { tag: 'injury:bleeding', label: 'Bleeding', color: 'bg-red-700' },
  { tag: 'airway:choking', label: 'Choking', color: 'bg-red-800' },
  { tag: 'condition:unresponsive', label: 'Not responding', color: 'bg-purple-700' },
  { tag: 'allergy:reaction', label: 'Allergic reaction', color: 'bg-pink-700' },
  { tag: 'condition:shock', label: 'Pale, cold, clammy', color: 'bg-indigo-700' },
  { tag: 'injury:head_spine', label: 'Head, neck or back', color: 'bg-blue-700' },
  { tag: 'injury:fracture', label: 'Broken bone', color: 'bg-yellow-700' },
  { tag: 'injury:burn', label: 'Burn', color: 'bg-orange-700' },
  { tag: 'env:heat', label: 'Too hot', color: 'bg-amber-700' },
  { tag: 'env:cold', label: 'Too cold', color: 'bg-cyan-700' },
  { tag: 'bite:snake', label: 'Snakebite', color: 'bg-green-800' },
];
