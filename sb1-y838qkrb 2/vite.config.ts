/// <reference types="vitest" />
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import { VitePWA } from 'vite-plugin-pwa';

// The public key the app trusts for protocol packs. scripts/prepare-engine.sh writes
// .tm-build/pack.pubkey (a throwaway key in dev/CI, VITE_TM_PACK_PUBKEY in releases).
function packPubkey(): string {
  const fromEnv = process.env.VITE_TM_PACK_PUBKEY?.trim();
  const file = resolve(__dirname, '.tm-build/pack.pubkey');
  const fromFile = existsSync(file) ? readFileSync(file, 'utf8').trim() : '';
  if (fromEnv && fromFile && fromEnv !== fromFile) {
    throw new Error('VITE_TM_PACK_PUBKEY differs from the key the pack was built with; run scripts/prepare-engine.sh again');
  }
  return fromEnv || fromFile;
}

export default defineConfig(({ mode }) => {
  const pubkey = packPubkey();
  if (mode !== 'test' && !/^[0-9a-f]{64}$/.test(pubkey)) {
    throw new Error('No pack public key. Run `bash scripts/prepare-engine.sh` (npm run build/dev do this).');
  }
  return {
    define: {
      'import.meta.env.VITE_TM_PACK_PUBKEY': JSON.stringify(pubkey),
    },
    plugins: [
      react(),
      VitePWA({
        registerType: 'autoUpdate',
        injectRegister: null,
        includeAssets: ['favicon.ico'],
        manifest: {
          name: 'TrailMedic.Org',
          short_name: 'TrailMedic',
          description: 'Emergency medical guidance for wilderness survival scenarios',
          theme_color: '#1F2937',
          background_color: '#111827',
          icons: [
            {
              src: '/icon-192x192.png',
              sizes: '192x192',
              type: 'image/png',
              purpose: 'any maskable',
            },
            {
              src: '/icon-512x512.png',
              sizes: '512x512',
              type: 'image/png',
              purpose: 'any maskable',
            },
          ],
        },
        workbox: {
          // App shell, engine (wasm) and the protocol pack: everything an assessment needs
          // with no signal. The retired service worker file is never precached.
          globPatterns: ['**/*.{js,css,html,ico,png,svg,woff2,wasm}', 'packs/*.json'],
          globIgnores: ['service-worker.js'],
          maximumFileSizeToCacheInBytes: 4 * 1024 * 1024,
          navigateFallback: '/index.html',
          cleanupOutdatedCaches: true,
        },
      }),
    ],
    build: {
      sourcemap: false,
      rollupOptions: {
        output: {
          manualChunks: {
            vendor: ['react', 'react-dom', 'react-router-dom'],
          },
        },
      },
    },
    test: {
      environment: 'jsdom',
      include: ['src/**/*.test.{ts,tsx}'],
      setupFiles: ['src/test/setup.ts'],
      testTimeout: 20000,
    },
  };
});
