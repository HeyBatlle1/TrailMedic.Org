// Intake: a few taps, then the engine takes over one step at a time. Every field may be
// left as "Not sure"; the engine treats unknown as the worse case and asks again.

import React, { useRef, useState } from 'react';
import { useNavigate, useSearchParams } from 'react-router-dom';
import { HelpCircle, Loader, MapPin, Play } from 'lucide-react';
import EmergencyDisclaimer from '../components/EmergencyDisclaimer';
import EmergencyLocationTracker from '../components/EmergencyLocationTracker';
import { useEngine } from '../engine/EngineContext';
import { AGE_BANDS, INTAKE_TAGS } from '../engine/labels';
import type { AgeBand, Intake } from '../engine/types';
import { createSession } from '../storage/sessions';
import type { GeoFix } from '../storage/db';
import type { LocationData } from '../types';

type Tri = boolean | null;

const TriQuestion: React.FC<{
  id: string;
  label: string;
  value: Tri;
  onChange: (v: Tri) => void;
}> = ({ id, label, value, onChange }) => {
  const opt = (v: Tri, text: string, testid: string) => (
    <button
      type="button"
      onClick={() => onChange(v)}
      aria-pressed={value === v}
      data-testid={`${id}-${testid}`}
      className={`min-h-[56px] flex-1 rounded-lg px-2 py-3 text-base font-bold transition ${
        value === v
          ? 'bg-green-700 text-white ring-2 ring-white'
          : v === null
            ? 'border-2 border-dashed border-gray-500 bg-gray-900 text-gray-200'
            : 'bg-gray-700 text-white'
      }`}
    >
      {v === null && <HelpCircle size={16} className="mr-1 inline-block align-[-2px]" />}
      {text}
    </button>
  );
  return (
    <fieldset className="space-y-2">
      <legend className="mb-2 text-base font-semibold text-white">{label}</legend>
      <div className="flex gap-2">
        {opt(true, 'Yes', 'yes')}
        {opt(false, 'No', 'no')}
        {opt(null, 'Not sure', 'unsure')}
      </div>
    </fieldset>
  );
};

const NewTriage: React.FC = () => {
  const navigate = useNavigate();
  const [params] = useSearchParams();
  const engine = useEngine();
  const [conscious, setConscious] = useState<Tri>(null);
  const [breathing, setBreathing] = useState<Tri>(null);
  const [bleeding, setBleeding] = useState<Tri>(null);
  const [age, setAge] = useState<AgeBand | null>(null);
  const [tags, setTags] = useState<string[]>(() => params.getAll('tag').filter((t) => INTAKE_TAGS.some((x) => x.tag === t)));
  const [mechanism, setMechanism] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [starting, setStarting] = useState(false);
  const location = useRef<GeoFix | undefined>(undefined);

  const toggleTag = (tag: string) => setTags((cur) => (cur.includes(tag) ? cur.filter((t) => t !== tag) : [...cur, tag]));

  const onLocation = (l: LocationData) => {
    location.current = { lat: l.latitude, lon: l.longitude, accuracy_m: l.accuracy, at: l.timestamp };
  };

  const start = async () => {
    if (engine.status !== 'ready' || starting) return;
    setStarting(true);
    setError(null);
    try {
      const intake: Intake = {
        conscious,
        breathing,
        obvious_bleeding: bleeding,
        age_band: age,
        tags,
        mechanism: mechanism.trim() ? mechanism.trim() : null,
      };
      const sv = engine.engine.start(intake);
      const rec = await createSession(sv, location.current);
      navigate(`/triage/${rec.id}`, { replace: true });
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setStarting(false);
    }
  };

  return (
    <div className="container mx-auto max-w-lg px-4 py-6 pb-28">
      <EmergencyDisclaimer />

      <h2 className="mb-1 text-xl font-bold text-white">Emergency Assessment</h2>
      <p className="mb-4 text-sm text-gray-300">
        Answer what you can, or press Start now. Anything left as "Not sure" is treated as the worse case and asked again.
      </p>

      {engine.status === 'error' && (
        <div className="mb-4 rounded-lg border border-red-800 bg-red-900/30 p-4 text-red-300" role="alert">
          The assessment engine could not start: {engine.error}
        </div>
      )}
      {error && (
        <div className="mb-4 rounded-lg border border-red-800 bg-red-900/30 p-4 text-red-300" role="alert">
          {error}
        </div>
      )}

      <div className="space-y-6 rounded-lg border border-gray-700 bg-gray-800 p-4">
        <TriQuestion id="conscious" label="Are they awake and responding?" value={conscious} onChange={setConscious} />
        <TriQuestion id="breathing" label="Are they breathing normally?" value={breathing} onChange={setBreathing} />
        <TriQuestion id="bleeding" label="Is there obvious heavy bleeding?" value={bleeding} onChange={setBleeding} />

        <fieldset>
          <legend className="mb-2 text-base font-semibold text-white">Age</legend>
          <div className="grid grid-cols-2 gap-2">
            {AGE_BANDS.map((a) => (
              <button
                key={a.value}
                type="button"
                aria-pressed={age === a.value}
                onClick={() => setAge(age === a.value ? null : a.value)}
                className={`min-h-[52px] rounded-lg px-2 py-2 font-bold ${age === a.value ? 'bg-green-700 text-white ring-2 ring-white' : 'bg-gray-700 text-white'}`}
              >
                {a.label}
              </button>
            ))}
          </div>
        </fieldset>

        <fieldset>
          <legend className="mb-2 text-base font-semibold text-white">What is going on? (tap all that apply)</legend>
          <div className="grid grid-cols-2 gap-2">
            {INTAKE_TAGS.map((t) => (
              <button
                key={t.tag}
                type="button"
                aria-pressed={tags.includes(t.tag)}
                onClick={() => toggleTag(t.tag)}
                data-testid={`tag-${t.tag}`}
                className={`min-h-[52px] rounded-lg px-2 py-2 text-sm font-bold text-white transition ${t.color} ${tags.includes(t.tag) ? 'ring-2 ring-white' : 'opacity-60'}`}
              >
                {t.label}
              </button>
            ))}
          </div>
        </fieldset>

        <div>
          <label htmlFor="mechanism" className="mb-1 block text-sm font-medium text-gray-300">
            What happened? (optional)
          </label>
          <textarea
            id="mechanism"
            value={mechanism}
            onChange={(e) => setMechanism(e.target.value)}
            maxLength={4000}
            className="h-20 w-full rounded-md border border-gray-600 bg-gray-700 px-3 py-2 text-white focus:outline-none focus:ring-2 focus:ring-green-500"
            placeholder="E.g., fell about 3 m onto rocks"
          />
          <p className="mt-1 text-xs text-gray-400">Saved with the assessment for your records. It does not change the steps.</p>
        </div>
      </div>

      <div className="mt-6">
        <EmergencyLocationTracker onLocationUpdate={onLocation} autoTrack={true} />
        <p className="mt-2 flex items-center text-xs text-gray-400">
          <MapPin size={12} className="mr-1" />
          The location is saved with the assessment on this phone.
        </p>
      </div>

      {/* Start stays within reach of a thumb. */}
      <div className="fixed inset-x-0 bottom-0 z-20 border-t border-gray-700 bg-gray-900/95 p-3 backdrop-blur">
        <div className="container mx-auto max-w-lg">
          <button
            type="button"
            onClick={start}
            disabled={engine.status !== 'ready' || starting}
            data-testid="start"
            className="flex min-h-[64px] w-full items-center justify-center gap-2 rounded-xl bg-red-700 px-4 text-xl font-extrabold text-white shadow-lg hover:bg-red-600 disabled:opacity-50"
          >
            {engine.status === 'loading' || starting ? <Loader className="animate-spin" size={22} /> : <Play size={22} />}
            {engine.status === 'loading' ? 'Loading…' : 'Start'}
          </button>
        </div>
      </div>
    </div>
  );
};

export default NewTriage;
