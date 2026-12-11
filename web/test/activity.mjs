import test from 'node:test';
import assert from 'node:assert/strict';
import { automaticCalls } from '../src/features/conversation/approvalMode.ts';
import { activityPage, nodeArtifacts } from '../src/features/jobs/activity.ts';
import { reference } from '../src/features/configuration/schema.ts';
test('activity pages retain exact large cursors, path ownership and ordering', () => {
  const item = {
    Sequence: '9007199254740993',
    Id: 'call',
    StepPath: 'batch/0/agent',
    Attempt: 1,
    Kind: 'Tool',
    State: 'Completed',
    Request: {},
    Result: { CallId: 'call', Name: 'Read', Content: {}, IsError: false, Artifacts: [] },
    StartedAt: 'now',
    UpdatedAt: 'now',
  };
  const page = { Items: [item], NextCursor: item.Sequence, Complete: true };
  assert.equal(activityPage(page, item.StepPath, '9007199254740992'), page);
  assert.throws(() => activityPage(page, 'batch/1/agent', '0'), { code: 'Protocol.Identity' });
  assert.throws(() => activityPage(page, item.StepPath, item.Sequence), { code: 'Protocol.Identity' });
  assert.throws(() => activityPage({ ...page, NextCursor: '9007199254740994' }, item.StepPath, '0'), {
    code: 'Protocol.Invalid',
  });
  assert.throws(() => activityPage({ ...page, Items: Array(9).fill(item) }, item.StepPath, '0'), {
    code: 'Protocol.Invalid',
  });
  assert.deepEqual(nodeArtifacts({ Artifacts: [null, { Owner: { Kind: 'Session', Id: 'other' } }] }, 's'), []);
  assert.equal(reference('Recipes', ['ModelBindings', 'reviewer']), 'Bindings');
});

test('activity approval identity cannot cross paths or attempts', () => {
  const approval = {
    Id: 'a',
    SessionId: 's',
    RunId: 'r',
    Call: { Id: 'call', Name: 'Write', Arguments: {} },
    Status: 'Pending',
    Workflow: { JobId: 'job', StepPath: 'write', Attempt: 1 },
  };
  const item = {
    Sequence: '1',
    Id: 'call',
    StepPath: 'write',
    Attempt: 1,
    Kind: 'Tool',
    State: 'Running',
    Request: {},
    Approval: approval,
    StartedAt: 'now',
    UpdatedAt: 'now',
  };
  const page = { Items: [item], NextCursor: '1', Complete: true };
  assert.equal(activityPage(page, 'write', '0'), page);
  for (const changed of [{ StepPath: 'other' }, { Attempt: 2 }])
    assert.throws(
      () =>
        activityPage(
          { ...page, Items: [{ ...item, Approval: { ...approval, Workflow: { ...approval.Workflow, ...changed } } }] },
          'write',
          '0',
        ),
      { code: 'Protocol.Identity' },
    );
  assert.throws(() => activityPage({ ...page, Items: [{ ...item, Result: { Receipt: {} } }] }, 'write', '0'), {
    code: 'Protocol.Invalid',
  });
});

test('a manual decision or a historical approval never labels a call as automatically approved', () => {
  const decisions = ['Operator', 'ApprovalMode', 'PermissionRule', undefined];
  const approvals = decisions.map((kind, i) => ({ Call: { Id: String(i) }, Decider: kind && { Kind: kind } }));
  assert.deepEqual([...automaticCalls(approvals)], ['1', '2']);
});
