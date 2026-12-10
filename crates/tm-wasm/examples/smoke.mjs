// Node smoke test for the built package (crates/tm-wasm/pkg).
//
//   node crates/tm-wasm/examples/smoke.mjs <compiled-pack.json> <public-key-hex>
//
// Loads the pack, starts a session, answers the first question with "unsure" (or
// skips it), replays, and checks replay matches. Exits non-zero on any mismatch.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const here = dirname(fileURLToPath(import.meta.url));
const pkg = join(here, "..", "pkg");
const { initSync, TrailMedicEngine, engineVersion } = await import(join(pkg, "tm_wasm.js"));
initSync({ module: readFileSync(join(pkg, "tm_wasm_bg.wasm")) });

const [packPath, pubkey] = process.argv.slice(2);
const engine = new TrailMedicEngine(readFileSync(packPath), pubkey);
console.log("engine", engineVersion(), "pack", engine.packHash);

let { session, view } = JSON.parse(engine.start(JSON.stringify({ conscious: null, tags: [] })));
console.log("first step:", view.current.node, "-", view.current.text);

const ev = view.current.kind === "question"
  ? { type: "answer", node: view.current.node, value: "unsure" }
  : { type: "skip", node: view.current.node };
({ session, view } = JSON.parse(engine.apply(JSON.stringify(session), JSON.stringify(ev))));
console.log("after", ev.type + ":", view.severity_level, "now at", view.current?.node);

const replayed = engine.replay(JSON.stringify(session));
if (replayed !== JSON.stringify(view)) {
  console.error("replay mismatch");
  process.exit(1);
}

try {
  engine.apply(JSON.stringify(session), JSON.stringify({ type: "answer", node: "no_such_node", value: "yes" }));
  console.error("expected an error");
  process.exit(1);
} catch (e) {
  const err = JSON.parse(e.message);
  console.log("error code for a bad node:", err.code);
}

try {
  new TrailMedicEngine(readFileSync(packPath), "00".repeat(32));
  console.error("expected a bad-key error");
  process.exit(1);
} catch (e) {
  console.log("wrong key refused:", JSON.parse(e.message).code);
}
console.log("ok");
