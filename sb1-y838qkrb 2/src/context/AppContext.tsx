import React, { createContext, useCallback, useContext, useEffect, useState, type ReactNode } from 'react';
import type { StoredContact } from '../storage/db';
import { addContact, deleteContact, listContacts, migrateLegacyContacts, type ContactInput } from '../storage/contacts';
import { onLocalChange } from '../storage/sessions';
import { useSync } from '../sync/SyncContext';

type AppContextType = {
  isOffline: boolean;
  contacts: StoredContact[];
  addContact: (c: ContactInput) => Promise<void>;
  removeContact: (id: string) => Promise<void>;
  /** Goes up whenever stored sessions or contacts change; lists re-read on it. */
  dataVersion: number;
};

const AppContext = createContext<AppContextType | undefined>(undefined);

export const AppProvider: React.FC<{ children: ReactNode }> = ({ children }) => {
  const { tombstones } = useSync();
  const [isOffline, setIsOffline] = useState(!navigator.onLine);
  const [contacts, setContacts] = useState<StoredContact[]>([]);
  const [dataVersion, setDataVersion] = useState(0);

  const reloadContacts = useCallback(async () => {
    setContacts(await listContacts());
  }, []);

  useEffect(() => {
    (async () => {
      await migrateLegacyContacts();
      await reloadContacts();
    })().catch((e) => console.error('Could not load contacts', e));
    return onLocalChange(() => {
      setDataVersion((v) => v + 1);
      void reloadContacts();
    });
  }, [reloadContacts]);

  useEffect(() => {
    const update = () => setIsOffline(!navigator.onLine);
    window.addEventListener('online', update);
    window.addEventListener('offline', update);
    return () => {
      window.removeEventListener('online', update);
      window.removeEventListener('offline', update);
    };
  }, []);

  return (
    <AppContext.Provider
      value={{
        isOffline,
        contacts,
        dataVersion,
        addContact: async (c) => {
          await addContact(c);
        },
        removeContact: async (id) => {
          await deleteContact(id, tombstones);
        },
      }}
    >
      {children}
    </AppContext.Provider>
  );
};

export const useAppContext = (): AppContextType => {
  const context = useContext(AppContext);
  if (context === undefined) {
    throw new Error('useAppContext must be used within an AppProvider');
  }
  return context;
};
