import React, { useState } from 'react';
import { Phone } from 'lucide-react';
import ActionButton from './ActionButton';
import { useAppContext } from '../context/AppContext';

const EmergencyServices: React.FC = () => {
  const { contacts } = useAppContext();
  const [open, setOpen] = useState(false);
  return (
    <div className="space-y-3">
      {open && (
        <div className="rounded-lg border border-red-800 bg-red-900/30 p-4">
          <h3 className="mb-2 text-lg font-bold text-white">Emergency Services</h3>
          <p className="mb-3 text-sm text-gray-300">If available, call emergency services immediately:</p>
          <div className="grid grid-cols-1 gap-2">
            {[
              ['911', 'US'],
              ['112', 'EU'],
              ['999', 'UK'],
            ].map(([n, where]) => (
              <a key={n} href={`tel:${n}`} className="flex min-h-[56px] items-center justify-center rounded-lg bg-red-700 px-4 py-3 font-bold text-white hover:bg-red-600">
                <Phone className="mr-2" size={18} />
                Call {n} ({where})
              </a>
            ))}
          </div>
          {contacts.length > 0 && (
            <div className="mt-3">
              <h4 className="mb-2 text-sm font-medium text-white">Your Emergency Contacts:</h4>
              <div className="space-y-2">
                {contacts.map((c) => (
                  <a key={c.id} href={`tel:${c.phone}`} className="flex min-h-[48px] items-center justify-between rounded-lg bg-gray-700 px-3 py-2 text-sm font-medium text-white hover:bg-gray-600">
                    <span>{c.name}</span>
                    <Phone size={14} />
                  </a>
                ))}
              </div>
            </div>
          )}
        </div>
      )}
      <ActionButton label="Emergency Services" onClick={() => setOpen((o) => !o)} icon={<Phone size={18} />} variant="danger" fullWidth />
    </div>
  );
};

export default EmergencyServices;
