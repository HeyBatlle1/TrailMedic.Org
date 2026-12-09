import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { registerSW } from 'virtual:pwa-register';
import App from './App.tsx';
import '@fontsource-variable/inter';
import './index.css';

// The service worker precaches the app, the engine (wasm) and the protocol pack, so an
// assessment works with no signal after the first visit. Not in dev or StackBlitz.
const isUnsupportedEnvironment =
  window.location.hostname.includes('stackblitz') || window.location.hostname.includes('webcontainer');

if (!isUnsupportedEnvironment && 'serviceWorker' in navigator) {
  registerSW({ immediate: true });
}

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>
);
