import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import StepCard from './StepCard';
import Summary from './Summary';
import type { CurrentView, View } from '../engine/types';

afterEach(cleanup);

const base: CurrentView = {
  protocol: 'bleeding',
  protocol_title: 'Severe bleeding',
  node: 'n1',
  kind: 'question',
  text: 'Is blood spurting or soaking through?',
  answers: [
    { value: 'yes', label: 'Yes' },
    { value: 'no', label: 'No' },
    { value: 'unsure', label: 'Unsure' },
  ],
  unit: null,
  evacuate: null,
  level: 'lay',
  review: 'unreviewed',
  visit: 1,
  max_visits: null,
  cite: [{ source: 'src1', title: 'Wilderness First Aid Guide', locator: 'ch. 3' }],
};

describe('StepCard renders exactly what the View says', () => {
  it('question: one big button per answer, Unsure included, sends the answer', () => {
    const onEvent = vi.fn();
    render(<StepCard current={base} onEvent={onEvent} />);
    expect(screen.getByTestId('step-text').textContent).toBe(base.text);
    expect(screen.getByText('Severe bleeding')).toBeTruthy();
    for (const a of base.answers) expect(screen.getByTestId(`answer-${a.value}`).textContent).toContain(a.label);
    fireEvent.click(screen.getByTestId('answer-unsure'));
    expect(onEvent).toHaveBeenCalledWith({ type: 'answer', node: 'n1', value: 'unsure' });
  });

  it('shows the citation, the training level and that it is not yet reviewed', () => {
    render(<StepCard current={base} onEvent={() => {}} />);
    expect(screen.getByTestId('citations').textContent).toContain('Wilderness First Aid Guide');
    expect(screen.getByTestId('citations').textContent).toContain('ch. 3');
    expect(screen.getByTestId('level').textContent).toContain('Anyone can do this');
    expect(screen.getByTestId('unreviewed').textContent).toMatch(/not yet clinically reviewed/i);
  });

  it('drops the unreviewed badge once a clinician has reviewed the step', () => {
    render(<StepCard current={{ ...base, review: 'reviewed', level: 'medic' }} onEvent={() => {}} />);
    expect(screen.queryByTestId('unreviewed')).toBeNull();
    expect(screen.getByTestId('level').textContent).toContain('Medic level');
  });

  it('measure: number with its unit; comma decimals; skip when it cannot be measured', () => {
    const onEvent = vi.fn();
    render(<StepCard current={{ ...base, kind: 'measure', node: 'm1', answers: [], unit: 'per_min', text: 'Count breaths for 30 seconds, double it.' }} onEvent={onEvent} />);
    const submit = screen.getByTestId('measure-submit') as HTMLButtonElement;
    expect(submit.disabled).toBe(true);
    fireEvent.change(screen.getByTestId('measure-input'), { target: { value: '22,5' } });
    fireEvent.click(submit);
    expect(onEvent).toHaveBeenCalledWith({ type: 'measure', node: 'm1', value: 22.5 });
    fireEvent.click(screen.getByTestId('skip'));
    expect(onEvent).toHaveBeenLastCalledWith({ type: 'skip', node: 'm1' });
  });

  it('action: Done, or move on if it cannot be done', () => {
    const onEvent = vi.fn();
    render(<StepCard current={{ ...base, kind: 'action', node: 'a1', answers: [], text: 'Press hard on the wound.' }} onEvent={onEvent} />);
    fireEvent.click(screen.getByTestId('done'));
    expect(onEvent).toHaveBeenCalledWith({ type: 'done', node: 'a1' });
    fireEvent.click(screen.getByTestId('skip'));
    expect(onEvent).toHaveBeenLastCalledWith({ type: 'skip', node: 'a1' });
  });

  it('outcome: shows how urgently to get out', () => {
    const onEvent = vi.fn();
    render(<StepCard current={{ ...base, kind: 'outcome', node: 'o1', answers: [], evacuate: 'now', text: 'Get help now.' }} onEvent={onEvent} />);
    expect(screen.getByTestId('outcome-evacuate').textContent).toBe('Evacuate now');
    fireEvent.click(screen.getByTestId('done'));
    expect(onEvent).toHaveBeenCalledWith({ type: 'done', node: 'o1' });
  });

  it('buttons are disabled while a step is being applied', () => {
    render(<StepCard current={base} onEvent={() => {}} busy />);
    expect((screen.getByTestId('answer-yes') as HTMLButtonElement).disabled).toBe(true);
  });

  it('a recheck says which check it is', () => {
    render(<StepCard current={{ ...base, visit: 2, max_visits: 3 }} onEvent={() => {}} />);
    expect(screen.getByTestId('step').textContent).toMatch(/check 2 of 3/i);
  });
});

describe('Summary', () => {
  const view: View = {
    severity_level: 'serious',
    immediate_actions: ['Press hard on the wound.'],
    assessment_steps: ['Check breathing.'],
    red_flags: ['Blood soaking through'],
    next_steps: ['Keep them warm.'],
    current: null,
    evacuate: 'soon',
    trail: [{ protocol: 'bleeding', node: 'n1', text: 'Is blood spurting?', event: 'answer', value: 'yes', outcome: 'Yes' }],
    done: true,
    pending_protocols: [],
    pack_hash: 'x',
    engine_version: '0',
  };

  it('shows severity, evacuation, red flags, the lists and the trail', () => {
    render(<Summary view={view} />);
    expect(screen.getByTestId('severity').textContent).toMatch(/serious/i);
    expect(screen.getByTestId('evacuate').textContent).toBe('Evacuate soon');
    expect(screen.getByTestId('red-flags').textContent).toContain('Blood soaking through');
    expect(screen.getByText('Immediate Actions Required')).toBeTruthy();
    expect(screen.queryByTestId('trail')).toBeNull();
    fireEvent.click(screen.getByText(/What happened so far \(1\)/));
    expect(screen.getByTestId('trail').textContent).toContain('Is blood spurting?');
  });

  it('shows no evacuation banner or red flags when the engine gives none', () => {
    render(<Summary view={{ ...view, evacuate: null, red_flags: [], trail: [] }} />);
    expect(screen.queryByTestId('evacuate')).toBeNull();
    expect(screen.queryByTestId('red-flags')).toBeNull();
    expect(screen.queryByText(/What happened so far/)).toBeNull();
  });
});
