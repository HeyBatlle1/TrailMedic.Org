// The whole app in jsdom with the real wasm engine and the real signed pack:
// intake -> one step at a time -> complete -> history -> resume.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { EngineProvider } from './engine/EngineContext';
import { SyncProvider } from './sync/SyncContext';
import { AppProvider } from './context/AppContext';
import { AppRoutes } from './App';
import { freshDb, nodeFactory, packFetch, PUBKEY } from './test/engine';
import { listSessions } from './storage/sessions';

const factory = async () => nodeFactory();

function renderApp(path: string) {
  return render(
    <EngineProvider factory={factory} pubkey={PUBKEY} fetchImpl={packFetch}>
      <SyncProvider serverUrl="">
        <AppProvider>
          <MemoryRouter initialEntries={[path]}>
            <AppRoutes />
          </MemoryRouter>
        </AppProvider>
      </SyncProvider>
    </EngineProvider>,
  );
}

/** How many steps the trail says have happened ("What happened so far (N)"). */
function trailCount(): number {
  const m = /What happened so far \((\d+)\)/.exec(document.body.textContent ?? '');
  return m ? Number(m[1]) : 0;
}

/** Answer whatever the current step asks, choosing the first option, until it is complete. */
async function clickThrough(): Promise<number> {
  for (let i = 0; i < 300; i++) {
    if (screen.queryByTestId('complete')) return i;
    const before = trailCount();
    const step = screen.getByTestId('step');
    const kind = step.getAttribute('data-kind');
    expect(screen.getByTestId('citations').textContent).not.toBe('');
    expect(screen.getByTestId('level')).toBeTruthy();
    if (kind === 'question') fireEvent.click(step.querySelector('[data-testid^="answer-"]')!);
    else if (kind === 'measure') fireEvent.click(screen.getByTestId('skip'));
    else fireEvent.click(screen.getByTestId('done'));
    await waitFor(() => expect(screen.queryByTestId('complete') !== null || trailCount() > before).toBe(true));
  }
  throw new Error('assessment never completed');
}

describe('a full assessment, offline, on the real engine', () => {
  beforeEach(freshDb);
  afterEach(cleanup);

  it('intake to completion, then resumes from history to the same summary', async () => {
    renderApp('/triage/new');
    await screen.findByTestId('start', undefined, { timeout: 10000 });
    fireEvent.click(screen.getByTestId('conscious-yes'));
    fireEvent.click(screen.getByTestId('breathing-yes'));
    fireEvent.click(screen.getByTestId('bleeding-yes'));
    fireEvent.click(screen.getByTestId('tag-injury:bleeding'));
    await waitFor(() => expect((screen.getByTestId('start') as HTMLButtonElement).disabled).toBe(false));
    fireEvent.click(screen.getByTestId('start'));

    await screen.findByTestId('step', undefined, { timeout: 10000 });
    expect(screen.getAllByTestId('severity').length).toBeGreaterThan(0);
    const steps = await clickThrough();
    expect(steps).toBeGreaterThan(2);

    const [rec] = await listSessions();
    expect(rec.view.done).toBe(true);
    expect(rec.revision).toBe(steps + 1);
    const severity = screen.getAllByTestId('severity')[0].textContent;
    cleanup();

    renderApp('/history');
    const row = await screen.findByText('Completed', undefined, { timeout: 10000 });
    await act(async () => {
      fireEvent.click(row.closest('button')!);
    });
    await screen.findByTestId('complete', undefined, { timeout: 10000 });
    expect(screen.getAllByTestId('severity')[0].textContent).toBe(severity);
  }, 60000);

  it('guides are built from the pack, with citations on every step', async () => {
    renderApp('/guides');
    const guides = await screen.findAllByTestId(/^guide-/, undefined, { timeout: 10000 });
    expect(guides.length).toBeGreaterThan(5);
    fireEvent.click(guides[0].querySelector('button')!);
    await waitFor(() => expect(guides[0].querySelectorAll('[data-testid="citations"]').length).toBeGreaterThan(0));
  });
});
