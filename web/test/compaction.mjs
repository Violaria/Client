import test from 'node:test';
import assert from 'node:assert/strict';
import { sessionSnapshot } from './support/sessionSnapshot.mjs';
import { runInput } from '../src/features/conversation/skills.ts';
import { ClientState, Submissions } from '../src/app/state.ts';
import { validateSnapshot, Failure } from '../src/protocol.ts';
import { translator } from '../src/l10n.ts';
class Memory {
  values = new Map();
  getItem(k) {
    return this.values.get(k) ?? null;
  }
  setItem(k, v) {
    this.values.set(k, v);
  }
  removeItem(k) {
    this.values.delete(k);
  }
}
const exclusive = async (_k, f) => f();
test('compact is a control command; literal escape and interrupted selector retain intent', () => {
  assert.deepEqual(runInput('/compact Keep paths', {}), {
    Input: '/compact',
    Compaction: { Instructions: 'Keep paths' },
  });
  assert.deepEqual(runInput('//compact literal', {}), { Input: '/compact literal' });
  assert.deepEqual(
    runInput('edited', {}, { Id: 'r', State: 'Interrupted', Compaction: { Instructions: 'original' } }),
    { Input: '/compact', AttemptOf: 'r', Compaction: { Instructions: 'original' } },
  );
  assert.throws(() => runInput('/compactness', null), { code: 'Skill.Command' });
});
test('lost compaction receipt retries exact key; wrong selector cannot clear intent or draft', async () => {
  const storage = new Memory();
  const state = new ClientState(storage, 'host', 'tab');
  state.setDraft('s', 'unsent conversation');
  const body = runInput('/compact Keep paths', {});
  let captured;
  const lost = new Submissions(state, exclusive, async (_s, p) => {
    captured = structuredClone(p);
    throw new Failure('Connection.Failed', 'lost');
  });
  await assert.rejects(lost.send('s', body));
  const receipt = { Id: 'r', SessionId: 's', State: 'Completed', CreatedAt: 'now' };
  const wrong = new Submissions(state, exclusive, async () => receipt);
  await assert.rejects(wrong.send('s'), { code: 'Protocol.Identity' });
  assert(state.pending('s'));
  const reloaded = new ClientState(storage, 'host', 'tab');
  const retry = new Submissions(reloaded, exclusive, async (_s, p) => {
    assert.equal(p.key, captured.key);
    assert.deepEqual(p.request, captured.request);
    return { ...receipt, Compaction: body.Compaction };
  });
  await assert.rejects(retry.send('s', runInput('/compact changed', {})), { code: 'Submission.Pending' });
  await retry.send('s');
  assert.equal(reloaded.pending('s'), null);
  assert.equal(reloaded.draft('s'), 'unsent conversation');
});
test('three languages explain retained history and measured savings', () => {
  for (const locale of ['en', 'zh-Hans', 'la']) {
    const t = translator(locale);
    assert(t('compactHelp').includes('/compact'));
    assert(t('compactHistory'));
    const line = t('compactDetail', { Before: '7000', After: '1200', Retained: '3' });
    for (const n of ['7000', '1200', '3']) assert(line.includes(n));
  }
});
test('compaction snapshot verifies owner before exposing checkpoint', () => {
  const measurement = {
    RequestId: 'r',
    Binding: { Id: 'b', Revision: 1 },
    Source: 'VllmTokenize',
    InputTokens: 80,
    ReservedOutputTokens: 20,
    ConfiguredContextTokens: 100,
    EffectiveContextTokens: 100,
    RemainingInputTokens: 0,
    Fits: true,
  };
  const compaction = {
    Id: 'c',
    SessionId: 's',
    RunId: 'r',
    ThroughMessageId: 'm',
    SourceDigest: '0'.repeat(64),
    Summary: 'summary',
    Prompt: { Id: 'p', Revision: 1 },
    PromptDigest: '1'.repeat(64),
    Before: measurement,
    After: measurement,
    SummarizedMessages: 3,
    RetainedMessages: 1,
    SummaryOutputTokens: 8,
  };
  const snapshot = {
    Cursor: '1',
    Session: {
      Id: 's',
      State: 'Active',
      Recipe: { Id: 'a', Revision: 1 },
      WorkspaceId: 'w',
      CreatedAt: 'x',
      Cursor: '1',
      Lifetime: 'Persistent',
      Activity: 'Idle',
    },
    Runs: [],
    Messages: [],
    Approvals: [],
    ConfigSnapshot: sessionSnapshot,
    Compaction: compaction,
  };
  assert.equal(validateSnapshot(snapshot).Compaction.Id, 'c');
  assert.throws(() => validateSnapshot({ ...snapshot, Compaction: { ...compaction, SessionId: 'other' } }), {
    code: 'Protocol.Identity',
  });
  const chunking = {
    SourceBytes: 300,
    SourceDigest: '2'.repeat(64),
    Steps: [
      { StartByte: 0, EndByte: 150, Measurement: measurement, OutputTokens: 4 },
      { StartByte: 150, EndByte: 300, Measurement: measurement, OutputTokens: 4 },
    ],
  };
  const reloaded = JSON.parse(JSON.stringify({ ...snapshot, Compaction: { ...compaction, Chunking: chunking } }));
  assert.deepEqual(validateSnapshot(reloaded).Compaction.Chunking, chunking);
  reloaded.Compaction.Chunking.Steps[0].OutputTokens = 0;
  assert.throws(() => validateSnapshot(reloaded), { code: 'Protocol.Invalid' });
  for (const locale of ['en', 'zh-Hans', 'la']) {
    const line = translator(locale)('chunkedDetail', { Count: '2', Bytes: '300', Tokens: '8' });
    for (const n of ['2', '300', '8']) assert(line.includes(n));
  }
});

test('workflow receipt and pending retries compare JSON fields without depending on map order', async () => {
  const state = new ClientState(new Memory(), 'host', 'tab');
  const body = {
    Input: 'workflow',
    Workflow: { Workflow: 'research', Input: { z: 1, a: { later: true, first: [2, 1] } } },
  };
  const sorted = { Workflow: 'research', Input: { a: { first: [2, 1], later: true }, z: 1 } };
  const lost = new Submissions(state, exclusive, async () => {
    throw new Failure('Connection.Failed', 'lost');
  });
  await assert.rejects(lost.send('s', body));
  const wrong = new Submissions(state, exclusive, async () => ({
    Id: 'r',
    SessionId: 's',
    State: 'Completed',
    CreatedAt: 'now',
    Workflow: { ...sorted, Input: { a: { first: [1, 2], later: true }, z: 1 } },
  }));
  await assert.rejects(wrong.send('s'), { code: 'Protocol.Identity' });
  assert(state.pending('s'));
  const ok = new Submissions(state, exclusive, async () => ({
    Id: 'r',
    SessionId: 's',
    State: 'Completed',
    CreatedAt: 'now',
    Workflow: sorted,
  }));
  await ok.send('s', { Input: 'workflow', Workflow: sorted });
  assert.equal(state.pending('s'), null);
});

test('automatic state validates owner and survives snapshot reconnect in every language', () => {
  const attempt = {
    Id: 'a',
    SessionId: 's',
    RunId: 'r',
    SourceDigest: '0'.repeat(64),
    State: 'Interrupted',
    InputTokens: 7000,
    ThresholdTokens: 6000,
    ReservedOutputTokens: 256,
    ChargedOutputTokens: 256,
    ErrorCode: 'Run.Interrupted',
  };
  const snapshot = {
    Cursor: '2',
    Session: {
      Id: 's',
      State: 'Paused',
      Recipe: { Id: 'a', Revision: 1 },
      WorkspaceId: 'w',
      CreatedAt: 'x',
      Cursor: '2',
      Lifetime: 'Persistent',
      Activity: 'Idle',
    },
    Runs: [],
    Messages: [],
    Approvals: [],
    ConfigSnapshot: sessionSnapshot,
    AutomaticCompaction: { ConsecutiveFailures: 3, LastAttempt: attempt },
  };
  assert.deepEqual(
    validateSnapshot(JSON.parse(JSON.stringify(snapshot))).AutomaticCompaction,
    snapshot.AutomaticCompaction,
  );
  assert.throws(
    () =>
      validateSnapshot({
        ...snapshot,
        AutomaticCompaction: { ...snapshot.AutomaticCompaction, LastAttempt: { ...attempt, SessionId: 'other' } },
      }),
    { code: 'Protocol.Identity' },
  );
  assert.throws(
    () =>
      validateSnapshot({
        ...snapshot,
        AutomaticCompaction: { ...snapshot.AutomaticCompaction, LastAttempt: { ...attempt, State: 'unknown' } },
      }),
    { code: 'Protocol.Invalid' },
  );
  for (const language of ['en', 'zh-Hans', 'la']) {
    const t = translator(language);
    for (const key of [
      'automaticCompactStarted',
      'automaticCompactCommitted',
      'automaticCompactFailed',
      'automaticCompactInterrupted',
    ])
      assert.notEqual(t(key), key);
    const line = t('automaticCompactDetail', {
      Input: '7000',
      Threshold: '6000',
      Reserved: '256',
      Charged: '256',
      Failures: '3',
    });
    for (const value of ['7000', '6000', '256', '3']) assert(line.includes(value));
    assert.notEqual(t('automaticCompactReset'), 'automaticCompactReset');
  }
});
