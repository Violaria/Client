import test from 'node:test';
import assert from 'node:assert/strict';
import { ClientState } from '../src/app/state.ts';
import { InputSubmissions, withdrawnHuman } from '../src/features/conversation/inputState.ts';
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
const exclusive = async (_key, fn) => fn();
const receipt = (p) => ({
  Id: 'input',
  SessionId: 's',
  Request: p.Request,
  State: 'Pending',
  CreatedAt: '2026-11-07T00:00:00Z',
});
test('queued intent survives response loss and reload with frozen timing and text', async () => {
  const storage = new Memory();
  let state = new ClientState(storage, 'host', 'tab');
  state.setDraft('s', 'original');
  const seen = [];
  let submit = new InputSubmissions(state, exclusive, async (s, p) => {
    seen.push(structuredClone(p));
    throw new Failure('Connection.Failed', 'Accepted response lost');
  });
  await assert.rejects(submit.send('s', { Input: 'original', Priority: 'Now' }));
  state = new ClientState(storage, 'host', 'tab');
  state.setDraft('s', 'edited');
  submit = new InputSubmissions(state, exclusive, async (s, p) => {
    seen.push(structuredClone(p));
    return { ...receipt(p), State: 'Consumed', RunId: 'run', MessageId: 'input' };
  });
  await assert.rejects(submit.send('s', { Input: 'original', Priority: 'Later' }), { code: 'Submission.Pending' });
  assert.equal((await submit.send('s')).Id, 'input');
  assert.deepEqual(seen[0].Request, seen[1].Request);
  assert.equal(seen[0].Key, seen[1].Key);
  assert.equal(state.inputPending('s'), null);
  assert.equal(state.draft('s'), 'edited');
  assert.equal(new ClientState(storage, 'other-host', 'tab').draft('s'), '');
});
test('input receipt mismatch or retry rejection never discards unknown acceptance', async () => {
  const state = new ClientState(new Memory(), 'h', 't');
  let submit = new InputSubmissions(state, exclusive, async (s, p) => ({
    ...receipt(p),
    Request: { Input: 'wrong', Priority: 'Next' },
  }));
  await assert.rejects(submit.send('s', { Input: 'correct', Priority: 'Next' }), { code: 'Protocol.Identity' });
  submit = new InputSubmissions(state, exclusive, async () => {
    throw new Failure('Auth.Required', 'expired', true);
  });
  await assert.rejects(submit.send('s'));
  assert.equal(state.inputPending('s').Attempts, 2);
});
test('withdrawal restoration is atomic, once per draft, and survives response-loss retry', () => {
  const memory = new Memory();
  let state = new ClientState(memory, 'h', 't');
  state.setDraft('s', 'existing');
  state.saveWithdrawal('s', 'id');
  state = new ClientState(memory, 'h', 't');
  assert.deepEqual(state.withdrawals('s'), ['id']);
  // Failure to persist must preserve both the old draft and recovery intent.
  const write = memory.setItem;
  memory.setItem = () => {
    throw Error('quota');
  };
  assert.throws(() => state.restoreInput('s', 'id', 'restored'), { code: 'Submission.Storage' });
  memory.setItem = write;
  assert.equal(state.draft('s'), 'existing');
  state.restoreInput('s', 'id', 'restored');
  state = new ClientState(memory, 'h', 't');
  state.restoreInput('s', 'id', 'restored');
  state.clearWithdrawal('s', 'id');
  assert.equal(state.draft('s'), 'restored\nexisting');
  assert.deepEqual(state.withdrawals('s'), []);
  assert.equal(new ClientState(memory, 'h', 'another-tab').draft('s'), '');
});

test('producer notifications never become human drafts even with a withdrawn receipt', () => {
  const value = {
    Id: 'i',
    SessionId: 's',
    State: 'Withdrawn',
    CreatedAt: '2026-11-07T00:00:00Z',
    Request: { Input: 'notification', Priority: 'Later' },
    Source: { Kind: 'SessionCron', TaskId: 'c', NominalUnixMs: 0 },
  };
  assert.throws(() => withdrawnHuman(value, 's', 'i'), { code: 'Protocol.Invalid' });
  delete value.Source;
  assert.equal(withdrawnHuman(value, 's', 'i').Request.Input, 'notification');
});
