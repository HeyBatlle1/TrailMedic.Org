import React from 'react';
import { Link } from 'react-router-dom';
import { Stethoscope, FileWarning, History, Cpu, Activity, WifiOff, Cloud } from 'lucide-react';
import EmergencyDisclaimer from '../components/EmergencyDisclaimer';
import ActionButton from '../components/ActionButton';
import EmergencyContacts from '../components/EmergencyContacts';
import { useSync } from '../sync/SyncContext';

const Home: React.FC = () => {
  const sync = useSync();
  const syncOn = sync.settings.enabled && sync.signedIn;

  return (
    <div className="container mx-auto px-4 py-6 max-w-lg">
      <div className="flex flex-col items-center mb-8">
        <div className="relative mb-6">
          <Cpu className="text-red-900" size={160} />
          <Activity className="absolute top-0 left-0 animate-pulse text-green-400" size={160} />
        </div>
        
        <h1 className="text-3xl font-bold text-white text-center mb-3">
          TrailMedic.Org
        </h1>
        <p className="text-gray-300 text-center">
          Step-by-step emergency medical guidance with GPS tracking for wilderness survival situations. Works with no signal.
        </p>

        {/* Where data lives */}
        {syncOn ? (
          <Link to="/settings" className="mt-4 bg-green-900/30 border border-green-700 rounded-lg p-3 w-full block">
            <div className="flex items-center justify-center">
              <Cloud className="text-green-400 mr-2" size={18} />
              <span className="text-green-300 text-sm font-medium">Sync on: assessments are backed up to the server</span>
            </div>
          </Link>
        ) : (
          <Link to="/settings" className="mt-4 bg-blue-900/30 border border-blue-700 rounded-lg p-3 w-full block">
            <div className="flex items-center justify-center">
              <WifiOff className="text-blue-400 mr-2" size={18} />
              <span className="text-blue-300 text-sm font-medium">Everything stays on this phone</span>
            </div>
          </Link>
        )}
      </div>

      <EmergencyDisclaimer />
      
      <div className="grid grid-cols-1 gap-4 mb-8">
        <Link to="/triage/new" className="block">
          <ActionButton 
            label="New Emergency Assessment"
            onClick={() => {}}
            icon={<Stethoscope size={20} />}
            variant="danger"
            fullWidth
          />
        </Link>
        
        <Link to="/guides" className="block">
          <ActionButton
            label="Medical Field Guides"
            onClick={() => {}}
            icon={<FileWarning size={20} />}
            variant="secondary"
            fullWidth
          />
        </Link>
        
        <Link to="/history" className="block">
          <ActionButton
            label="Assessment History"
            onClick={() => {}}
            icon={<History size={20} />}
            variant="secondary"
            fullWidth
          />
        </Link>
      </div>
      
      <EmergencyContacts />
      
      <footer className="mt-8 text-center">
        {/* Built with Bolt.New badge */}
        <div className="mb-4 flex justify-center">
          <a 
            href="https://bolt.new" 
            target="_blank" 
            rel="noopener noreferrer"
            className="inline-block transition-transform hover:scale-105"
          >
            <img 
              src="https://img.shields.io/badge/Built%20with-Bolt-blue?style=for-the-badge&logo=lightning&logoColor=white" 
              alt="Built with Bolt" 
              className="h-8 rounded shadow-lg border border-gray-600"
            />
          </a>
        </div>
        
        <div className="text-xs text-gray-500 space-y-1">
          <p>TrailMedic.Org v1.0</p>
          <p>For emergency use in wilderness survival situations only.</p>
          <p>Always seek professional medical help when available.</p>
        </div>
      </footer>
    </div>
  );
};

export default Home;