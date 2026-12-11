import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { messageCandidate, candidateBase, trialJob } from '../src/features/configuration/workflowCandidate.ts';
import { Drafts, materialize } from '../src/features/configuration/editor.ts';
import { executionGraph, overlapping } from '../src/features/jobs/executionGraph.ts';

const fixtures = JSON.parse(readFileSync(new URL('../../vendor/armillaryProtocolRust/fixtures.json', import.meta.url)));
const candidate = fixtures.find((f) => f.Type === 'WorkflowCandidate' && f.Valid).Value;
const text = JSON.stringify(candidate);
test('only an assistant proposal opens a separate draft, and publication ancestry must agree', () => {
  const blocks = [
    { Kind: 'Reasoning', Text: 'ignored' },
    { Kind: 'Text', Text: text },
  ];
  assert.deepEqual(messageCandidate({ Role: 'Assistant', Blocks: blocks }), candidate);
  for (const role of ['user', 'tool']) assert.equal(messageCandidate({ Role: role, Blocks: blocks }), undefined);
  assert.equal(messageCandidate({ Role: 'Assistant', Blocks: [{ Kind: 'Text', Text: '{}' }] }), undefined);
  assert.equal(candidateBase(candidate, []), '0');
  assert.throws(() => candidateBase(candidate, [candidate.Definition]), { code: 'Config.RevisionConflict' });
  const modified = {
    ...candidate,
    Base: { Id: candidate.Definition.Id, Revision: 1 },
    Definition: { ...candidate.Definition, Revision: 2 },
  };
  assert.equal(candidateBase(modified, [candidate.Definition]), '1');
  assert.throws(() => candidateBase({ ...modified, Base: { Id: 'Other', Revision: 1 } }, []), { code: 'Config.Input' });
  const values = new Map();
  const storage = { getItem: (k) => values.get(k) ?? null, setItem: (k, v) => values.set(k, v) };
  const store = new Drafts(storage, 'host/principal');
  const original = store.select('Workflows', modified.Definition, '1', 'published');
  store.set(original, ['TimeoutSeconds'], 73);
  const key = store.select('Workflows', modified.Definition, '1', JSON.stringify(['session', 'message']));
  assert.notEqual(key, original);
  assert.equal(materialize(store.get(original)).TimeoutSeconds, 73);
  assert.deepEqual(materialize(store.get(key)), modified.Definition);
  assert.equal(new Drafts(storage, 'host/other').book.active.Workflows, undefined);
});

test('opening an old trial follows descending Job pages and checks the Session of every result', async () => {
  const job = {
    Id: 'j',
    RunId: 'r',
    SessionId: 's',
    CallId: 'c',
    Kind: 'Escapement',
    State: 'Completed',
    CreatedAt: 't',
    UpdatedAt: 't',
    OutputCursor: '0',
    OutputTruncated: false,
    CancelRequested: false,
  };
  const cursors = [];
  const found = await trialJob('s', 'r', async (before) => {
    cursors.push(before);
    return before ? { Items: [job] } : { Items: [], NextCursor: '99' };
  });
  assert.equal(found.Id, 'j');
  assert.deepEqual(cursors, [undefined, '99']);
  await assert.rejects(
    trialJob('s', 'r', async () => ({ Items: [{ ...job, SessionId: 'other' }] })),
    { code: 'Protocol.Identity' },
  );
  await assert.rejects(
    trialJob('s', 'r', async () => ({ Items: [], NextCursor: '9' })),
    { code: 'Protocol.Invalid' },
  );
});

test('the graph resolves each recorded child invocation from the frozen plan and distinguishes attempts and missing evidence', () => {
  const flow = candidate.Definition,
    node = flow.Nodes[0];
  const root = {
    ...flow,
    Nodes: [{ ...node, Id: 'repeat', Kind: 'Loop', Config: { Workflow: 'child', MaxIterations: 3, StateSchema: {} } }],
  };
  const prepared = { Definition: root, Composition: { Definitions: { child: flow } } };
  const row = (stepPath, attempt) => ({
    NodeId: 'deliver',
    StepPath: stepPath,
    Attempt: attempt,
    State: 'Completed',
    StartedAt: '2026-01-01T00:00:00.001Z',
    UpdatedAt: '2026-01-01T00:00:01.001Z',
  });
  const a = row('repeat/Iterations/0/deliver', 1),
    b = row('repeat/Iterations/1/deliver', 2);
  const { groups, steps } = executionGraph({
    Preview: { Job: { Prepared: prepared } },
    WorkflowSteps: [a, b, { ...b, Attempt: 1 }],
  });
  assert.deepEqual([...groups.keys()], ['', 'repeat/Iterations/0', 'repeat/Iterations/1']);
  assert.deepEqual(
    steps.get(b.StepPath).map((s) => s.Attempt),
    [1, 2],
  );
  assert.equal(steps.has('repeat/Iterations/0/approval'), false);
  assert.deepEqual(
    executionGraph({ Preview: { Job: { Prepared: {} } }, WorkflowSteps: [{ ...a, StepPath: undefined }] }).groups.size,
    0,
  );
  const other = { ...a, NodeId: 'other', StepPath: 'other' };
  assert.deepEqual(overlapping(a, [a, other, { ...a, State: 'Skipped' }, { ...a, State: 'Waiting' }]), [other]);
});

test('effect review includes tools of referenced children while a recursive draft is being edited', async () => {
  const { trialEffects } = await import('../src/features/configuration/workflowCandidate.ts');
  const flow = candidate.Definition;
  const child = {
    ...flow,
    Id: 'child',
    Nodes: [
      { Id: 'write', Kind: 'toolWithEffects', Config: { Tool: 'Write' } },
      { Id: 'again', Kind: 'Subflow', Config: { Workflow: 'child' } },
    ],
  };
  const root = { ...flow, Nodes: [{ Id: 'review', Kind: 'Subflow', Config: { Workflow: 'child' } }] };
  assert.deepEqual(trialEffects(root, { child }, [{ Kind: 'toolWithEffects', SideEffect: 'Reconcile' }]), [
    'child@1/write · toolWithEffects · Write · Reconcile',
  ]);
});
