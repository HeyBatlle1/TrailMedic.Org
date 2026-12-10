import { BrowserRouter as Router, Routes, Route } from 'react-router-dom';
import { AppProvider } from './context/AppContext';
import { EngineProvider } from './engine/EngineContext';
import { SyncProvider } from './sync/SyncContext';
import Home from './pages/Home';
import NewTriage from './pages/NewTriage';
import TriageResult from './pages/TriageResult';
import History from './pages/History';
import Guides from './pages/Guides';
import Settings from './pages/Settings';
import AppHeader from './components/AppHeader';

export function AppRoutes() {
  return (
    <div className="min-h-screen bg-gray-900 text-white">
      <AppHeader />
      <main>
        <Routes>
          <Route path="/" element={<Home />} />
          <Route path="/triage/new" element={<NewTriage />} />
          <Route path="/triage/:id" element={<TriageResult />} />
          <Route path="/history" element={<History />} />
          <Route path="/guides" element={<Guides />} />
          <Route path="/settings" element={<Settings />} />
        </Routes>
      </main>
    </div>
  );
}

function App() {
  return (
    <EngineProvider>
      <SyncProvider>
        <AppProvider>
          <Router>
            <AppRoutes />
          </Router>
        </AppProvider>
      </SyncProvider>
    </EngineProvider>
  );
}

export default App;
