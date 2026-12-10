import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { messageCandidate, candidateBase, trialJob } from '../src/features/configuration/workflowCandidate.ts';
import { Drafts, materialize } from '../src/features/configuration/editor.ts';
import { executionGraph, overlapping } from '../src/features/jobs/executionGraph.ts';

const fixtures = JSON.parse(readFileSync(new URL('../../vendor/armillaryProtocolRust/fixtures.json', import.meta.url)));
const candidate = fixtures.find((f) => f.type === 'WorkflowCandidate' && f.valid).value;
const text = JSON.stringify(candidate);
test('only an assistant proposal opens a separate draft, and publication ancestry must agree', () => {
  const blocks = [
    { kind: 'reasoning', text: 'ignored' },
    { kind: 'text', text },
  ];
  assert.deepEqual(messageCandidate({ role: 'assistant', blocks }), candidate);
  for (const role of ['user', 'tool']) assert.equal(messageCandidate({ role, blocks }), undefined);
  assert.equal(messageCandidate({ role: 'assistant', blocks: [{ kind: 'text', text: '{}' }] }), undefined);
  assert.equal(candidateBase(candidate, []), '0');
  assert.throws(() => candidateBase(candidate, [candidate.definition]), { code: 'config.revisionConflict' });
  const modified = {
    ...candidate,
    base: { id: candidate.definition.id, revision: 1 },
    definition: { ...candidate.definition, revision: 2 },
  };
  assert.equal(candidateBase(modified, [candidate.definition]), '1');
  assert.throws(() => candidateBase({ ...modified, base: { id: 'Other', revision: 1 } }, []), { code: 'config.input' });
  const values = new Map();
  const storage = { getItem: (k) => values.get(k) ?? null, setItem: (k, v) => values.set(k, v) };
  const store = new Drafts(storage, 'host/principal');
  const original = store.select('workflows', modified.definition, '1', 'published');
  store.set(original, ['timeoutSeconds'], 73);
  const key = store.select('workflows', modified.definition, '1', JSON.stringify(['session', 'message']));
  assert.notEqual(key, original);
  assert.equal(materialize(store.get(original)).timeoutSeconds, 73);
  assert.deepEqual(materialize(store.get(key)), modified.definition);
  assert.equal(new Drafts(storage, 'host/other').book.active.workflows, undefined);
});

test('opening an old trial follows descending Job pages and checks the Session of every result', async () => {
  const job = {
    id: 'j',
    runId: 'r',
    sessionId: 's',
    callId: 'c',
    kind: 'escapement',
    state: 'completed',
    createdAt: 't',
    updatedAt: 't',
    outputCursor: '0',
    outputTruncated: false,
    cancelRequested: false,
  };
  const cursors = [];
  const found = await trialJob('s', 'r', async (before) => {
    cursors.push(before);
    return before ? { items: [job] } : { items: [], nextCursor: '99' };
  });
  assert.equal(found.id, 'j');
  assert.deepEqual(cursors, [undefined, '99']);
  await assert.rejects(
    trialJob('s', 'r', async () => ({ items: [{ ...job, sessionId: 'other' }] })),
    { code: 'protocol.identity' },
  );
  await assert.rejects(
    trialJob('s', 'r', async () => ({ items: [], nextCursor: '9' })),
    { code: 'protocol.invalid' },
  );
});

test('the graph resolves each recorded child invocation from the frozen plan and distinguishes attempts and missing evidence', () => {
  const flow = candidate.definition,
    node = flow.nodes[0];
  const root = {
    ...flow,
    nodes: [{ ...node, id: 'repeat', kind: 'loop', config: { workflow: 'child', maxIterations: 3, stateSchema: {} } }],
  };
  const prepared = { definition: root, composition: { definitions: { child: flow } } };
  const row = (stepPath, attempt) => ({
    nodeId: 'deliver',
    stepPath,
    attempt,
    state: 'completed',
    startedAt: '2026-01-01T00:00:00.001Z',
    updatedAt: '2026-01-01T00:00:01.001Z',
  });
  const a = row('repeat/iterations/0/deliver', 1),
    b = row('repeat/iterations/1/deliver', 2);
  const { groups, steps } = executionGraph({
    preview: { job: { prepared } },
    workflowSteps: [a, b, { ...b, attempt: 1 }],
  });
  assert.deepEqual([...groups.keys()], ['', 'repeat/iterations/0', 'repeat/iterations/1']);
  assert.deepEqual(
    steps.get(b.stepPath).map((s) => s.attempt),
    [1, 2],
  );
  assert.equal(steps.has('repeat/iterations/0/approval'), false);
  assert.deepEqual(
    executionGraph({ preview: { job: { prepared: {} } }, workflowSteps: [{ ...a, stepPath: undefined }] }).groups.size,
    0,
  );
  const other = { ...a, nodeId: 'other', stepPath: 'other' };
  assert.deepEqual(overlapping(a, [a, other, { ...a, state: 'skipped' }, { ...a, state: 'waiting' }]), [other]);
});

test('effect review includes tools of referenced children while a recursive draft is being edited', async () => {
  const { trialEffects } = await import('../src/features/configuration/workflowCandidate.ts');
  const flow = candidate.definition;
  const child = {
    ...flow,
    id: 'child',
    nodes: [
      { id: 'write', kind: 'toolWithEffects', config: { tool: 'Write' } },
      { id: 'again', kind: 'subflow', config: { workflow: 'child' } },
    ],
  };
  const root = { ...flow, nodes: [{ id: 'review', kind: 'subflow', config: { workflow: 'child' } }] };
  assert.deepEqual(trialEffects(root, { child }, [{ kind: 'toolWithEffects', sideEffect: 'reconcile' }]), [
    'child@1/write · toolWithEffects · Write · reconcile',
  ]);
});
