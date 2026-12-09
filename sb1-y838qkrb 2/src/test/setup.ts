// Vitest setup: in-memory IndexedDB, and the few browser APIs jsdom lacks.
import 'fake-indexeddb/auto';

window.scrollTo = () => {};
