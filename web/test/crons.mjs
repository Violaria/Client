import test from 'node:test';
import assert from 'node:assert/strict';
import { ClientState } from '../src/app/state.ts';
import { CronSubmissions, blank, request, stored } from '../src/features/crons/state.ts';
import { Failure } from '../src/protocol.ts';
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
const exclusive = async (_, fn) => fn();
const receipt = (p) => ({
  id: 'cron',
  sessionId: 's',
  request: p.request,
  state: 'scheduled',
  recurring: true,
  durable: true,
  fold: 'first',
  expiresAtUnixMs: 0,
  createdAtUnixMs: 1,
  nextDueUnixMs: 60000,
  timezoneDatabaseVersion: 'fixture',
});
const body = {
  cron: '* * * * *',
  prompt: '原文 /literal ē',
  timezone: 'Europe/London',
  durable: true,
  expiresAtUnixMs: 0,
};
test('schedule retry after reload preserves key, optional defaults, request, and edited form', async () => {
  const storage = new Memory(),
    seen = [];
  let state = new ClientState(storage, 'host', 'tab');
  state.setCronDraft('s', { ...blank(), prompt: 'edited' });
  let submissions = new CronSubmissions(state, exclusive, async (s, p) => {
    seen.push(structuredClone(p));
    throw new Failure('connection.lost', 'Accepted response lost');
  });
  await assert.rejects(submissions.send('s', body));
  state = new ClientState(storage, 'host', 'tab');
  submissions = new CronSubmissions(state, exclusive, async (s, p) => {
    seen.push(structuredClone(p));
    return { ...receipt(p), request: Object.fromEntries(Object.entries(p.request).reverse()) };
  });
  await assert.rejects(submissions.send('s', { ...body, timezone: 'UTC' }), { code: 'submission.pending' });
  assert.equal((await submissions.send('s')).id, 'cron');
  assert.equal(seen[0].key, seen[1].key);
  assert.deepEqual(seen[0].request, seen[1].request);
  assert.equal(state.cronPending('s'), null);
  assert.equal(stored(state.cronDraft('s')).prompt, 'edited');
  assert.equal(new ClientState(storage, 'other', 'tab').cronPending('s'), null);
  assert.equal(new ClientState(storage, 'host', 'another').cronDraft('s'), null);
});
test('wrong receipts and definitive rejection on retry retain unresolved creation', async () => {
  const state = new ClientState(new Memory(), 'host', 'tab');
  let submissions = new CronSubmissions(state, exclusive, async (s, p) => ({
    ...receipt(p),
    request: { ...p.request, prompt: 'changed' },
  }));
  await assert.rejects(submissions.send('s', body), { code: 'protocol.identity' });
  submissions = new CronSubmissions(state, exclusive, async () => {
    throw new Failure('auth.required', 'No token', true);
  });
  await assert.rejects(submissions.send('s'));
  assert.equal(state.cronPending('s').attempts, 2);
});
test('storage failure prevents transport; corrupt form and invalid expiry never silently reset', async () => {
  const memory = new Memory(),
    state = new ClientState(memory, 'host', 'tab');
  let calls = 0;
  memory.setItem = () => {
    throw Error('quota');
  };
  const submissions = new CronSubmissions(state, exclusive, async () => {
    calls++;
  });
  await assert.rejects(submissions.send('s', body), { code: 'submission.storage' });
  assert.equal(calls, 0);
  assert.throws(() => stored({}), { code: 'submission.storage' });
  assert.throws(() => request({ ...blank(), expiry: '-1' }), { code: 'cron.expiry' });
  assert.equal(request({ ...blank(), prompt: 'x', fold: 'second' }).fold, 'second');
});
