# TrailMedic.Org - Emergency Medical Guidance with GPS Tracking

![TrailMedic](https://images.pexels.com/photos/6502313/pexels-photo-6502313.jpeg)

[![Built with Bolt](https://img.shields.io/badge/Built%20with-Bolt-blue)](https://bolt.new)

TrailMedic.Org is a step-by-step emergency medical guidance application with real-time GPS tracking designed for wilderness survival situations where professional medical help is unavailable. This progressive web application (PWA) provides critical first-aid guidance, assessment tools, and location tracking for emergency situations.

## ⚠️ IMPORTANT DISCLAIMER

This application is:
- For emergency use in wilderness survival situations ONLY
- NOT a substitute for professional medical care
- To be used ONLY when professional medical help is unavailable
- A guidance tool, not a definitive medical authority

**ALWAYS seek professional medical help when available.**

## 🚀 Features

- **🆘 No sign-in needed**: Everything works the moment the app opens
- **🧭 One step at a time**: A short intake, then one question, measurement or action per screen, with big buttons that work one-handed
- **📖 Every step cited**: Each step shows its source, the training level it needs (anyone / first-aid trained / medic) and whether a clinician has reviewed it yet
- **🚦 Running summary**: Severity, whether and how urgently to evacuate, red flags, and what has happened so far
- **📶 Works with no signal**: The app, the engine and the protocols are cached on the phone
- **📍 GPS coordinates**: Precise lat/lng for rescue teams, with copy, share and open-in-maps
- **📚 Field guides**: Built from the same cited protocols the assessment uses
- **📞 Emergency contacts** and **📋 assessment history**, stored on the phone, resumable and exportable as JSON
- **☁️ Optional backup and sync**: Off by default; sign in with a passkey (no password, no email)

## 💻 Demo

A live demo of TrailMedic.Org is available at: [https://trailmedic.org](https://trailmedic.org)

## 🧠 How the guidance works

The steps come from a deterministic engine (`crates/tm-engine`, compiled to WebAssembly by
`crates/tm-wasm`) running signed protocol packs (`packs/`). No model and no network call
decides anything: the same answers always give the same steps, and what the screen shows
is the engine's View. The app checks the pack's signature before using it, and keeps the
last good pack on the phone so it still works offline.

## 🛠️ Tech Stack

- **Frontend**: React 18 with TypeScript, Vite, TailwindCSS, Lucide icons
- **Engine**: Rust compiled to WebAssembly (`crates/tm-wasm`)
- **Storage**: IndexedDB on the phone
- **Sync (optional)**: `crates/tm-server`, passkey sign-in, push/pull by revision
- **PWA**: Workbox service worker that caches the app, the wasm and the current pack

## 📦 Development

Needs Node 20+, a Rust toolchain with the `wasm32-unknown-unknown` target, and
`wasm-bindgen-cli` at the version in `Cargo.lock` (`TM_INSTALL_TOOLS=1` installs both).

```bash
cd "sb1-y838qkrb 2"
npm ci
npm run dev        # builds the engine and a locally signed pack, then starts Vite
npm test           # unit tests (vitest), using the real engine and pack
npm run build      # typecheck and production build
npm run test:e2e   # Playwright smoke test against the built app
```

`scripts/prepare-engine.sh` runs before `dev`, `build` and `test`. It builds the wasm into
`src/engine/wasm/` and the pack into `public/packs/`. Without a signing key it signs with a
throwaway key made under `/tmp` and deleted afterwards; it refuses to do that for a
production build.

### Settings

| Variable | Where | What |
| --- | --- | --- |
| `TM_PACK_SIGNING_KEY_FILE` | build machine | Path to the pack signing key file. Required for production builds. Never commit it. |
| `VITE_TM_PACK_PUBKEY` | build machine | The matching public key (64 hex characters). The app refuses packs not signed by it. |
| `VITE_TM_SERVER_URL` | build machine | tm-server origin for optional sync. Leave empty to build without sync. |

Make a key pair with `cargo run -p tm-packs --bin tm-pack -- keygen --out <file>`.

## 🔐 Privacy

- Nothing leaves the phone unless the person turns on backup and sync in Settings.
- Settings says exactly what is sent when it is on: answers, steps shown, summaries, the
  "what happened" text, GPS location and emergency contacts.
- The server stores synced data encrypted, but can decrypt it (it is not end-to-end).
- Location sharing is always started by the person.

## 🚀 Deployment

`npm run build` writes `dist/`. The deploy needs the Rust toolchain and the settings
above, and a Content Security Policy that allows WebAssembly (`'wasm-unsafe-eval'` in
`script-src`) and, if sync is on, the tm-server origin in `connect-src`.

## 📱 PWA Installation

TrailMedic.Org can be installed as a Progressive Web App on both desktop and mobile devices:

1. Visit the application in a supported browser
2. Look for the "Add to Home Screen" prompt
3. Follow the installation instructions

## 🤝 Contributing

Contributions are welcome! Please read our [Contributing Guidelines](CONTRIBUTING.md) first.

1. Fork the repository
2. Create your feature branch (`git checkout -b feature/AmazingFeature`)
3. Commit your changes (`git commit -m 'Add some AmazingFeature'`)
4. Push to the branch (`git push origin feature/AmazingFeature`)
5. Open a Pull Request

## 📄 License

This project is licensed under the MIT License - see the [LICENSE](LICENSE) file for details.

## 👥 Authors

- **HeyBatlle1** - *Initial work* - [GitHub Profile](https://github.com/HeyBatlle1)

## 🙏 Acknowledgments

- Emergency medical professionals who provided guidance
- The open-source community
- All contributors and testers

## 📞 Support

For support, please open an issue in the GitHub repository.

## 🆘 Emergency Use Guidelines

1. **Tap "New Emergency Assessment"**: no sign-in
2. **Answer the short intake**: conscious, breathing, bleeding, age, what happened
3. **Follow one step at a time**, tapping the answer or "Done"
4. **Watch the summary** for evacuation and red flags
5. **Share GPS coordinates** with rescue teams
