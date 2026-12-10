import test from 'node:test';
import assert from 'node:assert/strict';
import { automaticCalls } from '../src/features/conversation/approvalMode.ts';
import { activityPage, nodeArtifacts } from '../src/features/jobs/activity.ts';
import { reference } from '../src/features/configuration/schema.ts';
test('activity pages retain exact large cursors, path ownership and ordering', () => {
  const item = {
    sequence: '9007199254740993',
    id: 'call',
    stepPath: 'batch/0/agent',
    attempt: 1,
    kind: 'tool',
    state: 'completed',
    request: {},
    result: { callId: 'call', name: 'Read', content: {}, isError: false, artifacts: [] },
    startedAt: 'now',
    updatedAt: 'now',
  };
  const page = { items: [item], nextCursor: item.sequence, complete: true };
  assert.equal(activityPage(page, item.stepPath, '9007199254740992'), page);
  assert.throws(() => activityPage(page, 'batch/1/agent', '0'), { code: 'protocol.identity' });
  assert.throws(() => activityPage(page, item.stepPath, item.sequence), { code: 'protocol.identity' });
  assert.throws(() => activityPage({ ...page, nextCursor: '9007199254740994' }, item.stepPath, '0'), {
    code: 'protocol.invalid',
  });
  assert.throws(() => activityPage({ ...page, items: Array(9).fill(item) }, item.stepPath, '0'), {
    code: 'protocol.invalid',
  });
  assert.deepEqual(nodeArtifacts({ artifacts: [null, { owner: { kind: 'session', id: 'other' } }] }, 's'), []);
  assert.equal(reference('recipes', ['modelBindings', 'reviewer']), 'bindings');
});

test('activity approval identity cannot cross paths or attempts', () => {
  const approval = {
    id: 'a',
    sessionId: 's',
    runId: 'r',
    call: { id: 'call', name: 'Write', arguments: {} },
    status: 'pending',
    workflow: { jobId: 'job', stepPath: 'write', attempt: 1 },
  };
  const item = {
    sequence: '1',
    id: 'call',
    stepPath: 'write',
    attempt: 1,
    kind: 'tool',
    state: 'running',
    request: {},
    approval,
    startedAt: 'now',
    updatedAt: 'now',
  };
  const page = { items: [item], nextCursor: '1', complete: true };
  assert.equal(activityPage(page, 'write', '0'), page);
  for (const changed of [{ stepPath: 'other' }, { attempt: 2 }])
    assert.throws(
      () =>
        activityPage(
          { ...page, items: [{ ...item, approval: { ...approval, workflow: { ...approval.workflow, ...changed } } }] },
          'write',
          '0',
        ),
      { code: 'protocol.identity' },
    );
  assert.throws(() => activityPage({ ...page, items: [{ ...item, result: { receipt: {} } }] }, 'write', '0'), {
    code: 'protocol.invalid',
  });
});

test('a manual decision or a historical approval never labels a call as automatically approved', () => {
  const decisions = ['operator', 'approvalMode', 'permissionRule', undefined];
  const approvals = decisions.map((kind, i) => ({ call: { id: String(i) }, decider: kind && { kind } }));
  assert.deepEqual([...automaticCalls(approvals)], ['1', '2']);
});
