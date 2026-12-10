import test from 'node:test';
import assert from 'node:assert/strict';
import {
  CandidateSubmissions,
  candidatePage,
  candidateDetail,
  candidateRoute,
} from '../src/features/conversation/candidates.ts';
import { Failure } from '../src/protocol.ts';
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
const exclusive = async (_key, fn) => fn(),
  digest = 'a'.repeat(64),
  attempt = `sampling:${'b'.repeat(64)}:1`;
const summary = {
  sequence: 1,
  attemptId: attempt,
  resultId: 'result',
  resultDigest: digest,
  owner: { kind: 'run', sessionId: 's', runId: 'run' },
  policy: { kind: 'manual' },
};
const choose = { kind: 'choose', attempt, request: { resultDigest: digest, candidateId: 'second' } };
const recover = { kind: 'recover', run: 'run', request: { attemptId: attempt, resultDigest: digest } };
const detail = {
  selection: summary,
  outputTokens: 20,
  candidates: [
    { id: 'first', index: 0, blocks: [{ kind: 'text', text: 'first' }] },
    { id: 'second', index: 1, blocks: [{ kind: 'text', text: 'second' }] },
  ],
};
const run = { id: 'run', sessionId: 's', state: 'running', createdAt: '2026-11-10T00:00:00Z' };
test('candidate pages enforce Session ownership, increasing cursors and bounded previews', () => {
  assert.deepEqual(candidatePage({ items: [summary], nextSequence: 1 }, 's', 0).items, [summary]);
  for (const value of [
    { items: [summary, summary] },
    { items: [summary], nextSequence: 2 },
    { items: [], nextSequence: 1 },
    { items: [{ ...summary, owner: { ...summary.owner, sessionId: 'other' } }] },
  ])
    assert.throws(() => candidatePage(value, 's', 0));
  assert.throws(() => candidatePage({ items: [summary] }, 's', 1));
  assert.deepEqual(candidateDetail(detail, 's', attempt), detail);
  for (const value of [
    { ...detail, selection: { ...summary, attemptId: 'other' } },
    { ...detail, candidates: [detail.candidates[0], detail.candidates[0]] },
    { ...detail, candidates: [{ ...detail.candidates[0], native: { private: true } }] },
    { ...detail, selection: { ...summary, candidateId: 'missing' } },
  ])
    assert.throws(() => candidateDetail(value, 's', attempt));
});
test('candidate commands encode composite attempt IDs and keep recovery separate from choice', () => {
  assert.equal(
    candidateRoute('s', choose).target.path,
    `/api/v2/sessions/s/modelSelections/${encodeURIComponent(attempt)}/choose`,
  );
  assert.equal(candidateRoute('s', recover).target.path, '/api/v2/sessions/s/runs/run/recoverCandidates');
  assert.equal(candidateRoute('s', recover).target.method, 'POST');
  assert.throws(() => candidateRoute('s', { ...recover, owner: 'forged' }));
  assert.throws(() => candidateRoute('s', { ...choose, request: { ...choose.request, owner: 'forged' } }));
});
test('lost choice reply survives reload and cannot become another branch', async () => {
  const storage = new Memory(),
    sent = [];
  let state = new CandidateSubmissions(storage, 'host', exclusive, async (p) => {
    sent.push(structuredClone(p));
    throw new Failure('connection.failed', 'lost reply');
  });
  await assert.rejects(state.send('s', choose));
  state = new CandidateSubmissions(storage, 'host', exclusive, async (p) => {
    sent.push(structuredClone(p));
    return { ...summary, candidateId: 'second' };
  });
  await assert.rejects(state.send('s', { ...choose, request: { ...choose.request, candidateId: 'first' } }), {
    code: 'submission.pending',
  });
  assert.equal(new CandidateSubmissions(storage, 'other-host', exclusive, async () => {}).pending('s'), null);
  await state.send('s');
  assert.equal(sent[0].key, sent[1].key);
  assert.deepEqual(sent[0].mutation, sent[1].mutation);
  assert.equal(state.pending('s'), null);
});
test('recovery retains its exact Run digest and idempotency key after uncertain acceptance', async () => {
  const storage = new Memory(),
    sent = [];
  let state = new CandidateSubmissions(storage, 'host', exclusive, async (p) => {
    sent.push(structuredClone(p));
    throw new Failure('connection.failed', 'lost');
  });
  await assert.rejects(state.send('s', recover));
  state = new CandidateSubmissions(storage, 'host', exclusive, async (p) => {
    sent.push(structuredClone(p));
    return run;
  });
  await state.send('s');
  assert.equal(sent[0].key, sent[1].key);
  assert.deepEqual(sent[0].mutation, sent[1].mutation);
  assert.equal(state.pending('s'), null);
});
test('foreign, stale and different acknowledgements never clear a pending operation', async () => {
  for (const [m, value] of [
    [recover, { ...run, sessionId: 'other' }],
    [recover, { ...run, id: 'other' }],
    [choose, { ...summary, candidateId: 'first' }],
    [choose, { ...summary, candidateId: 'second', resultDigest: 'f'.repeat(64) }],
  ]) {
    const storage = new Memory();
    const state = new CandidateSubmissions(storage, 'host', exclusive, async () => value);
    await assert.rejects(state.send('s', m), { code: 'protocol.identity' });
    assert(state.pending('s'));
  }
});
test('failed durable storage prevents transport; corrupt intent is never overwritten', async () => {
  const storage = new Memory();
  let calls = 0;
  const state = new CandidateSubmissions(storage, 'h', exclusive, async () => {
    calls++;
  });
  storage.setItem = () => {
    throw Error('quota');
  };
  await assert.rejects(state.send('s', choose), { code: 'submission.storage' });
  assert.equal(calls, 0);
  storage.values.set(state.key('s'), '{broken');
  await assert.rejects(state.send('s', choose), { code: 'submission.storage' });
  assert.equal(calls, 0);
  assert.equal(storage.values.get(state.key('s')), '{broken');
});
test('only a definite first rejection clears intent; rejected retries retain uncertainty', async () => {
  const storage = new Memory();
  let first = true;
  const state = new CandidateSubmissions(storage, 'h', exclusive, async () => {
    throw new Failure('model.selectionConflict', 'conflict', first);
  });
  await assert.rejects(state.send('s', choose));
  assert.equal(state.pending('s'), null);
  first = false;
  await assert.rejects(state.send('s', choose));
  first = true;
  await assert.rejects(state.send('s'));
  assert.equal(state.pending('s').attempts, 2);
});
test('simultaneous tab operation is refused by the shared exclusive boundary', async () => {
  let locked = false,
    release;
  const exclusive = async (_key, fn) => {
    if (locked) throw new Failure('submission.busy', 'busy');
    locked = true;
    try {
      return await fn();
    } finally {
      locked = false;
    }
  };
  const storage = new Memory();
  let calls = 0;
  const request = async () => {
    calls++;
    await new Promise((r) => (release = r));
    return { ...summary, candidateId: 'second' };
  };
  const one = new CandidateSubmissions(storage, 'h', exclusive, request),
    two = new CandidateSubmissions(storage, 'h', exclusive, request);
  const task = one.send('s', choose);
  await assert.rejects(two.send('s', choose), { code: 'submission.busy' });
  release();
  await task;
  assert.equal(calls, 1);
});
test('candidate presentation is available in English Chinese and Latin', () => {
  for (const language of ['en', 'zh-Hans', 'la']) {
    const t = translator(language);
    for (const key of [
      'candidates',
      'candidateShow',
      'candidateChoose',
      'candidateRecover',
      'candidatePending',
      'candidatePreviewHelp',
      'candidateFirstPage',
      'candidateEmpty',
      'candidateOwner',
      'candidatePolicyManual',
      'candidatePolicyIndex',
      'candidatePolicyModel',
    ])
      assert(t(key).length > 0);
    assert(t('candidateSelected', { id: 'second' }).includes('second'));
  }
});
