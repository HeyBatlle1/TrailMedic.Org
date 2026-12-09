// Assessments saved by the previous version of the app (localStorage `injuryHistory`).
// They were not made by the protocol engine, so they are not shown as guidance. The
// person can export them or delete them; nothing is removed unless they ask.

const KEY = 'injuryHistory';

export function legacyAssessmentCount(storage: Storage = localStorage): number {
  try {
    const raw = storage.getItem(KEY);
    const parsed = raw ? (JSON.parse(raw) as unknown) : [];
    return Array.isArray(parsed) ? parsed.length : 0;
  } catch {
    return 0;
  }
}

export function legacyAssessments(storage: Storage = localStorage): unknown[] {
  try {
    const parsed = JSON.parse(storage.getItem(KEY) ?? '[]') as unknown;
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

export function deleteLegacyAssessments(storage: Storage = localStorage): void {
  storage.removeItem(KEY);
}
