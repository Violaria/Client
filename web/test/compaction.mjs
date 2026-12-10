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
    input: '/compact',
    compaction: { instructions: 'Keep paths' },
  });
  assert.deepEqual(runInput('//compact literal', {}), { input: '/compact literal' });
  assert.deepEqual(
    runInput('edited', {}, { id: 'r', state: 'interrupted', compaction: { instructions: 'original' } }),
    { input: '/compact', attemptOf: 'r', compaction: { instructions: 'original' } },
  );
  assert.throws(() => runInput('/compactness', null), { code: 'skill.command' });
});
test('lost compaction receipt retries exact key; wrong selector cannot clear intent or draft', async () => {
  const storage = new Memory();
  const state = new ClientState(storage, 'host', 'tab');
  state.setDraft('s', 'unsent conversation');
  const body = runInput('/compact Keep paths', {});
  let captured;
  const lost = new Submissions(state, exclusive, async (_s, p) => {
    captured = structuredClone(p);
    throw new Failure('connection.failed', 'lost');
  });
  await assert.rejects(lost.send('s', body));
  const receipt = { id: 'r', sessionId: 's', state: 'completed', createdAt: 'now' };
  const wrong = new Submissions(state, exclusive, async () => receipt);
  await assert.rejects(wrong.send('s'), { code: 'protocol.identity' });
  assert(state.pending('s'));
  const reloaded = new ClientState(storage, 'host', 'tab');
  const retry = new Submissions(reloaded, exclusive, async (_s, p) => {
    assert.equal(p.key, captured.key);
    assert.deepEqual(p.request, captured.request);
    return { ...receipt, compaction: body.compaction };
  });
  await assert.rejects(retry.send('s', runInput('/compact changed', {})), { code: 'submission.pending' });
  await retry.send('s');
  assert.equal(reloaded.pending('s'), null);
  assert.equal(reloaded.draft('s'), 'unsent conversation');
});
test('three languages explain retained history and measured savings', () => {
  for (const locale of ['en', 'zh-Hans', 'la']) {
    const t = translator(locale);
    assert(t('compactHelp').includes('/compact'));
    assert(t('compactHistory'));
    const line = t('compactDetail', { before: '7000', after: '1200', retained: '3' });
    for (const n of ['7000', '1200', '3']) assert(line.includes(n));
  }
});
test('compaction snapshot verifies owner before exposing checkpoint', () => {
  const measurement = {
    requestId: 'r',
    binding: { id: 'b', revision: 1 },
    source: 'vllmTokenize',
    inputTokens: 80,
    reservedOutputTokens: 20,
    configuredContextTokens: 100,
    effectiveContextTokens: 100,
    remainingInputTokens: 0,
    fits: true,
  };
  const compaction = {
    id: 'c',
    sessionId: 's',
    runId: 'r',
    throughMessageId: 'm',
    sourceDigest: '0'.repeat(64),
    summary: 'summary',
    prompt: { id: 'p', revision: 1 },
    promptDigest: '1'.repeat(64),
    before: measurement,
    after: measurement,
    summarizedMessages: 3,
    retainedMessages: 1,
    summaryOutputTokens: 8,
  };
  const snapshot = {
    cursor: '1',
    session: {
      id: 's',
      state: 'active',
      recipe: { id: 'a', revision: 1 },
      workspaceId: 'w',
      createdAt: 'x',
      cursor: '1',
      lifetime: 'persistent',
      activity: 'idle',
    },
    runs: [],
    messages: [],
    approvals: [],
    configSnapshot: sessionSnapshot,
    compaction,
  };
  assert.equal(validateSnapshot(snapshot).compaction.id, 'c');
  assert.throws(() => validateSnapshot({ ...snapshot, compaction: { ...compaction, sessionId: 'other' } }), {
    code: 'protocol.identity',
  });
  const chunking = {
    sourceBytes: 300,
    sourceDigest: '2'.repeat(64),
    steps: [
      { startByte: 0, endByte: 150, measurement, outputTokens: 4 },
      { startByte: 150, endByte: 300, measurement, outputTokens: 4 },
    ],
  };
  const reloaded = JSON.parse(JSON.stringify({ ...snapshot, compaction: { ...compaction, chunking } }));
  assert.deepEqual(validateSnapshot(reloaded).compaction.chunking, chunking);
  reloaded.compaction.chunking.steps[0].outputTokens = 0;
  assert.throws(() => validateSnapshot(reloaded), { code: 'protocol.invalid' });
  for (const locale of ['en', 'zh-Hans', 'la']) {
    const line = translator(locale)('chunkedDetail', { count: '2', bytes: '300', tokens: '8' });
    for (const n of ['2', '300', '8']) assert(line.includes(n));
  }
});

test('workflow receipt and pending retries compare JSON fields without depending on map order', async () => {
  const state = new ClientState(new Memory(), 'host', 'tab');
  const body = {
    input: 'workflow',
    workflow: { workflow: 'research', input: { z: 1, a: { later: true, first: [2, 1] } } },
  };
  const sorted = { workflow: 'research', input: { a: { first: [2, 1], later: true }, z: 1 } };
  const lost = new Submissions(state, exclusive, async () => {
    throw new Failure('connection.failed', 'lost');
  });
  await assert.rejects(lost.send('s', body));
  const wrong = new Submissions(state, exclusive, async () => ({
    id: 'r',
    sessionId: 's',
    state: 'completed',
    createdAt: 'now',
    workflow: { ...sorted, input: { a: { first: [1, 2], later: true }, z: 1 } },
  }));
  await assert.rejects(wrong.send('s'), { code: 'protocol.identity' });
  assert(state.pending('s'));
  const ok = new Submissions(state, exclusive, async () => ({
    id: 'r',
    sessionId: 's',
    state: 'completed',
    createdAt: 'now',
    workflow: sorted,
  }));
  await ok.send('s', { input: 'workflow', workflow: sorted });
  assert.equal(state.pending('s'), null);
});

test('automatic state validates owner and survives snapshot reconnect in every language', () => {
  const attempt = {
    id: 'a',
    sessionId: 's',
    runId: 'r',
    sourceDigest: '0'.repeat(64),
    state: 'interrupted',
    inputTokens: 7000,
    thresholdTokens: 6000,
    reservedOutputTokens: 256,
    chargedOutputTokens: 256,
    errorCode: 'run.interrupted',
  };
  const snapshot = {
    cursor: '2',
    session: {
      id: 's',
      state: 'paused',
      recipe: { id: 'a', revision: 1 },
      workspaceId: 'w',
      createdAt: 'x',
      cursor: '2',
      lifetime: 'persistent',
      activity: 'idle',
    },
    runs: [],
    messages: [],
    approvals: [],
    configSnapshot: sessionSnapshot,
    automaticCompaction: { consecutiveFailures: 3, lastAttempt: attempt },
  };
  assert.deepEqual(
    validateSnapshot(JSON.parse(JSON.stringify(snapshot))).automaticCompaction,
    snapshot.automaticCompaction,
  );
  assert.throws(
    () =>
      validateSnapshot({
        ...snapshot,
        automaticCompaction: { ...snapshot.automaticCompaction, lastAttempt: { ...attempt, sessionId: 'other' } },
      }),
    { code: 'protocol.identity' },
  );
  assert.throws(
    () =>
      validateSnapshot({
        ...snapshot,
        automaticCompaction: { ...snapshot.automaticCompaction, lastAttempt: { ...attempt, state: 'unknown' } },
      }),
    { code: 'protocol.invalid' },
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
      input: '7000',
      threshold: '6000',
      reserved: '256',
      charged: '256',
      failures: '3',
    });
    for (const value of ['7000', '6000', '256', '3']) assert(line.includes(value));
    assert.notEqual(t('automaticCompactReset'), 'automaticCompactReset');
  }
});
