/// <reference types="vite/client" />
/// <reference types="vite-plugin-pwa/client" />

interface ImportMetaEnv {
  /** Ed25519 public key (64 hex) the app trusts for protocol packs. Set at build time. */
  readonly VITE_TM_PACK_PUBKEY?: string;
  /** tm-server base URL for optional sync. Empty: sync is not offered. */
  readonly VITE_TM_SERVER_URL?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
