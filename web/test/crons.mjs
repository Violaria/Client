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
  Id: 'cron',
  SessionId: 's',
  Request: p.Request,
  State: 'Scheduled',
  Recurring: true,
  Durable: true,
  Fold: 'First',
  ExpiresAtUnixMs: 0,
  CreatedAtUnixMs: 1,
  NextDueUnixMs: 60000,
  TimezoneDatabaseVersion: 'fixture',
});
const body = {
  Cron: '* * * * *',
  Prompt: '原文 /literal ē',
  Timezone: 'Europe/London',
  Durable: true,
  ExpiresAtUnixMs: 0,
};
test('schedule retry after reload preserves key, optional defaults, request, and edited form', async () => {
  const storage = new Memory(),
    seen = [];
  let state = new ClientState(storage, 'host', 'tab');
  state.setCronDraft('s', { ...blank(), prompt: 'edited' });
  let submissions = new CronSubmissions(state, exclusive, async (s, p) => {
    seen.push(structuredClone(p));
    throw new Failure('Connection.Lost', 'Accepted response lost');
  });
  await assert.rejects(submissions.send('s', body));
  state = new ClientState(storage, 'host', 'tab');
  submissions = new CronSubmissions(state, exclusive, async (s, p) => {
    seen.push(structuredClone(p));
    return { ...receipt(p), Request: Object.fromEntries(Object.entries(p.Request).reverse()) };
  });
  await assert.rejects(submissions.send('s', { ...body, Timezone: 'UTC' }), { code: 'Submission.Pending' });
  assert.equal((await submissions.send('s')).Id, 'cron');
  assert.equal(seen[0].Key, seen[1].Key);
  assert.deepEqual(seen[0].Request, seen[1].Request);
  assert.equal(state.cronPending('s'), null);
  assert.equal(stored(state.cronDraft('s')).prompt, 'edited');
  assert.equal(new ClientState(storage, 'other', 'tab').cronPending('s'), null);
  assert.equal(new ClientState(storage, 'host', 'another').cronDraft('s'), null);
});
test('wrong receipts and definitive rejection on retry retain unresolved creation', async () => {
  const state = new ClientState(new Memory(), 'host', 'tab');
  let submissions = new CronSubmissions(state, exclusive, async (s, p) => ({
    ...receipt(p),
    Request: { ...p.Request, Prompt: 'changed' },
  }));
  await assert.rejects(submissions.send('s', body), { code: 'Protocol.Identity' });
  submissions = new CronSubmissions(state, exclusive, async () => {
    throw new Failure('Auth.Required', 'No token', true);
  });
  await assert.rejects(submissions.send('s'));
  assert.equal(state.cronPending('s').Attempts, 2);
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
  await assert.rejects(submissions.send('s', body), { code: 'Submission.Storage' });
  assert.equal(calls, 0);
  assert.throws(() => stored({}), { code: 'Submission.Storage' });
  assert.throws(() => request({ ...blank(), expiry: '-1' }), { code: 'Cron.Expiry' });
  assert.equal(request({ ...blank(), prompt: 'x', fold: 'Second' }).Fold, 'Second');
});
