// Emergency contacts on the phone.

import { db, kvGet, kvSet, newId, type StoredContact } from './db';
import { notifyLocalChange } from './sessions';

export interface ContactInput {
  name: string;
  phone: string;
  relationship?: string;
}

export async function listContacts(): Promise<StoredContact[]> {
  const all = await (await db()).getAll('contacts');
  return all.filter((c) => !c.deleted).sort((a, b) => a.name.localeCompare(b.name));
}

export async function allContactRecords(): Promise<StoredContact[]> {
  return (await db()).getAll('contacts');
}

export async function addContact(input: ContactInput): Promise<StoredContact> {
  const rec: StoredContact = {
    id: newId(),
    name: input.name.trim(),
    phone: input.phone.trim(),
    ...(input.relationship?.trim() ? { relationship: input.relationship.trim() } : {}),
    revision: 1,
    synced_revision: 0,
    updated_at: Date.now(),
  };
  await (await db()).add('contacts', rec);
  notifyLocalChange();
  return rec;
}

export async function deleteContact(id: string, tombstone: boolean): Promise<void> {
  const d = await db();
  const tx = d.transaction('contacts', 'readwrite');
  const cur = await tx.store.get(id);
  if (cur) {
    if (tombstone) {
      await tx.store.put({
        id: cur.id,
        name: '',
        phone: '',
        revision: cur.revision + 1,
        synced_revision: cur.synced_revision,
        updated_at: Date.now(),
        deleted: true,
      });
    } else {
      await tx.store.delete(id);
    }
  }
  await tx.done;
  notifyLocalChange();
}

const MIGRATED_KEY = 'migrated_local_contacts_v1';

/**
 * The previous version kept contacts in localStorage under `emergencyContacts`. Copy them
 * in once (with new UUIDs, which the sync server needs). The old copy is left in place.
 */
export async function migrateLegacyContacts(storage: Storage = localStorage): Promise<number> {
  if (await kvGet<boolean>(MIGRATED_KEY)) return 0;
  let count = 0;
  try {
    const raw = storage.getItem('emergencyContacts');
    const old = raw ? (JSON.parse(raw) as unknown) : [];
    if (Array.isArray(old)) {
      for (const c of old) {
        if (c && typeof c.name === 'string' && typeof c.phone === 'string' && c.name.trim() && c.phone.trim()) {
          await addContact({
            name: c.name,
            phone: c.phone,
            relationship: typeof c.relationship === 'string' ? c.relationship : undefined,
          });
          count++;
        }
      }
    }
  } catch {
    // unreadable old data: nothing to migrate
  }
  await kvSet(MIGRATED_KEY, true);
  return count;
}
