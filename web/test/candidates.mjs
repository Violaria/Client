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
  Sequence: 1,
  AttemptId: attempt,
  ResultId: 'result',
  ResultDigest: digest,
  Owner: { Kind: 'Run', SessionId: 's', RunId: 'run' },
  Policy: { Kind: 'Manual' },
};
const choose = { kind: 'choose', attempt, request: { ResultDigest: digest, CandidateId: 'second' } };
const recover = { kind: 'recover', run: 'run', request: { AttemptId: attempt, ResultDigest: digest } };
const detail = {
  Selection: summary,
  OutputTokens: 20,
  Candidates: [
    { Id: 'first', Index: 0, Blocks: [{ Kind: 'Text', Text: 'first' }] },
    { Id: 'second', Index: 1, Blocks: [{ Kind: 'Text', Text: 'second' }] },
  ],
};
const run = { Id: 'run', SessionId: 's', State: 'Running', CreatedAt: '2026-11-10T00:00:00Z' };
test('candidate pages enforce Session ownership, increasing cursors and bounded previews', () => {
  assert.deepEqual(candidatePage({ Items: [summary], NextSequence: 1 }, 's', 0).Items, [summary]);
  for (const value of [
    { Items: [summary, summary] },
    { Items: [summary], NextSequence: 2 },
    { Items: [], NextSequence: 1 },
    { Items: [{ ...summary, Owner: { ...summary.Owner, SessionId: 'other' } }] },
  ])
    assert.throws(() => candidatePage(value, 's', 0));
  assert.throws(() => candidatePage({ Items: [summary] }, 's', 1));
  assert.deepEqual(candidateDetail(detail, 's', attempt), detail);
  for (const value of [
    { ...detail, Selection: { ...summary, AttemptId: 'other' } },
    { ...detail, Candidates: [detail.Candidates[0], detail.Candidates[0]] },
    { ...detail, Candidates: [{ ...detail.Candidates[0], Native: { private: true } }] },
    { ...detail, Selection: { ...summary, CandidateId: 'missing' } },
  ])
    assert.throws(() => candidateDetail(value, 's', attempt));
});
test('candidate commands encode composite attempt IDs and keep recovery separate from choice', () => {
  assert.equal(
    candidateRoute('s', choose).target.path,
    `/Api/V3/Sessions/s/ModelSelections/${encodeURIComponent(attempt)}/Choose`,
  );
  assert.equal(candidateRoute('s', recover).target.path, '/Api/V3/Sessions/s/Runs/run/RecoverCandidates');
  assert.equal(candidateRoute('s', recover).target.method, 'POST');
  assert.throws(() => candidateRoute('s', { ...recover, Owner: 'forged' }));
  assert.throws(() => candidateRoute('s', { ...choose, request: { ...choose.request, Owner: 'forged' } }));
});
test('lost choice reply survives reload and cannot become another branch', async () => {
  const storage = new Memory(),
    sent = [];
  let state = new CandidateSubmissions(storage, 'host', exclusive, async (p) => {
    sent.push(structuredClone(p));
    throw new Failure('Connection.Failed', 'lost reply');
  });
  await assert.rejects(state.send('s', choose));
  state = new CandidateSubmissions(storage, 'host', exclusive, async (p) => {
    sent.push(structuredClone(p));
    return { ...summary, CandidateId: 'second' };
  });
  await assert.rejects(state.send('s', { ...choose, request: { ...choose.request, CandidateId: 'first' } }), {
    code: 'Submission.Pending',
  });
  assert.equal(new CandidateSubmissions(storage, 'other-host', exclusive, async () => {}).pending('s'), null);
  await state.send('s');
  assert.equal(sent[0].Key, sent[1].Key);
  assert.deepEqual(sent[0].mutation, sent[1].mutation);
  assert.equal(state.pending('s'), null);
});
test('recovery retains its exact Run digest and idempotency key after uncertain acceptance', async () => {
  const storage = new Memory(),
    sent = [];
  let state = new CandidateSubmissions(storage, 'host', exclusive, async (p) => {
    sent.push(structuredClone(p));
    throw new Failure('Connection.Failed', 'lost');
  });
  await assert.rejects(state.send('s', recover));
  state = new CandidateSubmissions(storage, 'host', exclusive, async (p) => {
    sent.push(structuredClone(p));
    return run;
  });
  await state.send('s');
  assert.equal(sent[0].Key, sent[1].Key);
  assert.deepEqual(sent[0].mutation, sent[1].mutation);
  assert.equal(state.pending('s'), null);
});
test('foreign, stale and different acknowledgements never clear a pending operation', async () => {
  for (const [m, value] of [
    [recover, { ...run, SessionId: 'other' }],
    [recover, { ...run, Id: 'other' }],
    [choose, { ...summary, CandidateId: 'first' }],
    [choose, { ...summary, CandidateId: 'second', ResultDigest: 'f'.repeat(64) }],
  ]) {
    const storage = new Memory();
    const state = new CandidateSubmissions(storage, 'host', exclusive, async () => value);
    await assert.rejects(state.send('s', m), { code: 'Protocol.Identity' });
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
  await assert.rejects(state.send('s', choose), { code: 'Submission.Storage' });
  assert.equal(calls, 0);
  storage.values.set(state.key('s'), '{broken');
  await assert.rejects(state.send('s', choose), { code: 'Submission.Storage' });
  assert.equal(calls, 0);
  assert.equal(storage.values.get(state.key('s')), '{broken');
});
test('only a definite first rejection clears intent; rejected retries retain uncertainty', async () => {
  const storage = new Memory();
  let first = true;
  const state = new CandidateSubmissions(storage, 'h', exclusive, async () => {
    throw new Failure('Model.SelectionConflict', 'conflict', first);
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
    if (locked) throw new Failure('Submission.Busy', 'busy');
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
    return { ...summary, CandidateId: 'second' };
  };
  const one = new CandidateSubmissions(storage, 'h', exclusive, request),
    two = new CandidateSubmissions(storage, 'h', exclusive, request);
  const task = one.send('s', choose);
  await assert.rejects(two.send('s', choose), { code: 'Submission.Busy' });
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
    assert(t('candidateSelected', { Id: 'second' }).includes('second'));
  }
});
