import { beforeEach, describe, expect, it } from 'vitest';
import { EngineError, toEngineError } from './engine';
import { loadEngine } from './loader';
import { parsePackContent, protocolMaxSeverity, sortedProtocols } from './pack';
import type { EngineEvent, View } from './types';
import { freshDb, nodeFactory, offlineFetch, packFetch, PUBKEY, shippedPackBytes } from '../test/engine';

const opts = () => ({ pubkey: PUBKEY, factory: nodeFactory(), fetchImpl: packFetch });

function firstChoice(view: View): EngineEvent {
  const c = view.current!;
  if (c.kind === 'question') return { type: 'answer', node: c.node, value: c.answers[0].value };
  if (c.kind === 'measure') return { type: 'measure', node: c.node, value: 16 };
  return { type: 'done', node: c.node };
}

describe('engine in the browser build', () => {
  beforeEach(freshDb);

  it('loads the shipped, signed pack and runs a session to the end', async () => {
    const { client, pack, source } = await loadEngine(opts());
    expect(source).toBe('shipped');
    expect(client.packHash).toMatch(/^[0-9a-f]{64}$/);
    expect(pack.pack.protocol.some((p) => p.id === 'primary_survey')).toBe(true);

    let { session, view } = client.start({
      conscious: true,
      breathing: true,
      obvious_bleeding: true,
      age_band: 'adult',
      tags: ['injury:bleeding'],
      mechanism: 'fell onto rocks',
    });
    expect(view.current?.protocol).toBe('primary_survey');
    expect(view.current?.cite.length).toBeGreaterThan(0);
    expect(view.current?.answers.some((a) => a.value === 'unsure')).toBe(true);

    for (let i = 0; i < 200 && view.current; i++) {
      ({ session, view } = client.apply(session, firstChoice(view)));
    }
    expect(view.done).toBe(true);
    expect(view.current).toBeNull();
    // One trail entry per tap, plus one for each recheck loop that ran out.
    expect(view.trail.filter((t) => t.event !== "visit_limit").length).toBe(session.events.length - 1);
    // Replay of the stored log gives the same screen, byte for byte.
    expect(JSON.stringify(client.replay(session))).toBe(JSON.stringify(view));
  });

  it('turns engine errors into EngineError with the stable code', async () => {
    const { client } = await loadEngine(opts());
    const { session, view } = client.start({ conscious: null, breathing: null, obvious_bleeding: null, age_band: null, tags: [], mechanism: null });
    const next = client.apply(session, firstChoice(view));
    // Tapping the old step again (double tap) is refused as stale and changes nothing.
    expect(() => client.apply(next.session, firstChoice(view))).toThrowError(EngineError);
    try {
      client.apply(next.session, firstChoice(view));
    } catch (e) {
      expect((e as EngineError).code).toBe('stale_node');
    }
    try {
      client.apply(session, { type: 'answer', node: 'no_such_node', value: 'yes' });
    } catch (e) {
      expect((e as EngineError).code).toBe('unknown_node');
    }
  });

  it('refuses a pack signed by another key', async () => {
    await expect(loadEngine({ ...opts(), pubkey: '00'.repeat(32) })).rejects.toThrow(/No usable protocol pack/);
    await expect(loadEngine({ ...opts(), pubkey: 'not-a-key' })).rejects.toThrow(/public key/);
  });

  it('falls back to the last good pack kept on the phone when the shipped one cannot load', async () => {
    const first = await loadEngine(opts());
    const second = await loadEngine({ ...opts(), fetchImpl: offlineFetch });
    expect(second.source).toBe('stored');
    expect(second.client.packHash).toBe(first.client.packHash);
    expect(second.shippedError).toMatch(/Failed to fetch/);
  });

  it('with no network and nothing stored, says so', async () => {
    await expect(loadEngine({ ...opts(), fetchImpl: offlineFetch })).rejects.toThrow(/No usable protocol pack/);
  });

  it('parses error messages from the wasm module', () => {
    expect(toEngineError(new Error('{"code":"bad_measure","message":"NaN"}')).code).toBe('bad_measure');
    expect(toEngineError(new Error('boom')).code).toBe('unknown');
  });
});

describe('pack content for the guides', () => {
  it('lists protocols in run order with their worst severity', () => {
    const pack = parsePackContent(shippedPackBytes());
    const order = sortedProtocols(pack.pack).map((p) => p.id);
    expect(order[0]).toBe('primary_survey');
    const hem = pack.pack.protocol.find((p) => p.id === 'hemorrhage');
    expect(hem && protocolMaxSeverity(hem)).toBe('critical');
    // Every node the guides show carries a citation, a level and a review status.
    for (const p of pack.pack.protocol) {
      for (const n of p.node) {
        expect(n.cite?.length).toBeGreaterThan(0);
        expect(n.level).toBeTruthy();
        expect(n.review).toBeTruthy();
      }
    }
  });
});
