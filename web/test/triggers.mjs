import test from 'node:test';
import assert from 'node:assert/strict';
import { TriggerState, blank, definition, expiryInput, expiryValue, form } from '../src/features/triggers/state.ts';
import { Failure } from '../src/protocol.ts';
class Memory {
  data = new Map();
  getItem(k) {
    return this.data.get(k) ?? null;
  }
  setItem(k, v) {
    this.data.set(k, v);
  }
}
const draft = { ...blank(), id: 'daily', recipe: 'r', workspace: 'work', input: 'look', schedule: 'event' };
const d = definition(draft),
  view = {
    definition: d,
    version: 1,
    state: 'paused',
    createdAt: '2026-11-07T00:00:00Z',
    updatedAt: '2026-11-07T00:00:00Z',
    dependencyDigest: 'a'.repeat(64),
    timezoneDatabaseVersion: '2026b',
  };
const event = {
  operation: 'deliverTriggerEvent',
  triggerId: 'daily',
  body: { revision: 1, name: 'ready', idempotencyKey: 'same-key', payload: { x: 1 } },
};
const receipt = {
  id: 'fire',
  triggerId: 'daily',
  revision: 1,
  occurrenceKey: 'event:same-key',
  state: 'pending',
  nominalUnixMs: 1000,
  createdAt: '2026-11-07T00:00:00Z',
  updatedAt: '2026-11-07T00:00:00Z',
};
test('trigger draft fields survive switching and reload; invalid numbers are not coerced', () => {
  const storage = new Memory(),
    s = new TriggerState(storage, 'host');
  s.edit({ ...draft, grace: '-', schema: '{"incomplete":' });
  s.select('other', blank());
  s.select('new', blank());
  const loaded = new TriggerState(storage, 'host');
  assert.equal(loaded.book.drafts.new.grace, '-');
  assert.equal(loaded.book.drafts.new.schema, '{"incomplete":');
  assert.throws(() => definition(loaded.book.drafts.new));
  assert.equal(new TriggerState(storage, 'other').book.drafts.new.id, '');
  assert.equal(form(view).revision, '2');
  assert.equal(form(view).expected, '1');
});
test('lost event receipt survives reload and retries exactly the original body', async () => {
  const storage = new Memory();
  let s = new TriggerState(storage, 'host');
  const seen = [];
  await assert.rejects(
    s.submit(async (target, body) => {
      seen.push([target, body]);
      throw new Failure('connection.failed', 'lost');
    }, event),
  );
  s = new TriggerState(storage, 'host');
  await assert.rejects(
    s.submit(async () => receipt, { ...event, body: { ...event.body, payload: { x: 2 } } }),
    { code: 'trigger.uncertain' },
  );
  await s.submit(async (target, body) => {
    seen.push([target, body]);
    return receipt;
  });
  assert.deepEqual(seen[0], seen[1]);
  assert.deepEqual([seen[0][0].method, seen[0][0].path], ['POST', '/api/v2/triggers/daily/events']);
  assert.equal(s.book.pending, undefined);
});
test('wrong identity and storage failure preserve intent before another event can be sent', async () => {
  const storage = new Memory(),
    s = new TriggerState(storage, 'host');
  let calls = 0;
  storage.setItem = () => {
    throw Error('quota');
  };
  await assert.rejects(
    s.submit(async () => {
      calls++;
      return receipt;
    }, event),
    { code: 'config.storage' },
  );
  assert.equal(calls, 0);
  storage.setItem = Memory.prototype.setItem;
  await assert.rejects(
    s.submit(async () => ({ ...receipt, triggerId: 'foreign' }), event),
    { code: 'protocol.identity' },
  );
  assert(s.book.pending);
  await assert.rejects(
    s.submit(async () => {
      throw new Failure('auth.required', 'expired', true);
    }),
    { code: 'auth.required' },
  );
  assert.equal(s.book.pending.attempts, 2);
});
test('publication with lost response is reconciled against exact saved definition', async () => {
  const s = new TriggerState(new Memory(), 'host');
  const publish = { operation: 'publishTrigger', body: { expectedVersion: 0, definition: d } };
  const result = await s.submit(async (target) => {
    if (target.method === 'POST') throw new Failure('connection.failed', 'lost');
    assert.equal(target.path, '/api/v2/triggers/daily');
    return view;
  }, publish);
  assert.deepEqual(result, view);
  assert.equal(s.book.pending, undefined);
  await assert.rejects(
    s.submit(async (target) => {
      if (target.method === 'POST') throw new Failure('connection.failed', 'lost');
      return { ...view, definition: { ...d, workspaceId: 'other' } };
    }, publish),
  );
  assert(s.book.pending);
});
test('an expiry round-trips through local date and time text, and no expiry stays 0', () => {
  const ms = new Date(2026, 11, 24, 18, 30).getTime();
  assert.equal(expiryInput(String(ms)), '2026-12-24T18:30');
  assert.equal(expiryValue('2026-12-24T18:30'), String(ms));
  assert.equal(expiryInput('0'), '');
  assert.equal(expiryValue(''), '0');
  assert.equal(expiryValue('not a date'), '0');
});
