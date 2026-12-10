import test from 'node:test';
import assert from 'node:assert/strict';
import { query, UsageReader, timestamp, word } from '../src/features/gateway/usage.ts';
import { send } from '../src/features/gateway/client.ts';
import { translator } from '../src/l10n.ts';
const features = ['modelGatewayManagement'];
const filters = {
  from: '2026-11-09T00:00',
  until: '2026-11-10T00:00',
  limit: '1',
  instance: 'account',
  consumer: 'deferent.generate',
  call: 'call',
  state: 'settled',
};
function row() {
  return {
    sequence: 1,
    call: {
      callId: 'call',
      owner: { kind: 'host', operationId: 'example' },
      consumer: 'deferent.generate',
      purpose: 'generate',
      requestDigest: 'a'.repeat(64),
      createdAtUnixMs: 1794182400000,
    },
    attempt: {
      attemptId: 'attempt',
      callId: 'call',
      number: 1,
      state: 'settled',
      dispatchEvidence: 'responseAccepted',
      decision: {
        callId: 'call',
        attemptId: 'attempt',
        consumer: 'deferent.generate',
        target: {
          target: { kind: 'model', reference: { id: 'brain', revision: 1 } },
          instance: { id: 'account', revision: 1 },
          driver: 'openaiChat',
          driverDigest: 'b'.repeat(64),
          model: 'model',
        },
        selectionOrdinal: 0,
        candidates: [{ candidateId: 'primary', state: 'selected' }],
        decidedAtUnixMs: 1794182400000,
      },
      reservations: [],
      createdAtUnixMs: 1794182400000,
    },
  };
}
test('UTC interval is strict, bounded, excludes its end and preserves typed filters', () => {
  const result = query(filters);
  assert.equal(result.fromUnixMs, Date.UTC(2026, 10, 9));
  assert.equal(result.untilUnixMs, Date.UTC(2026, 10, 10));
  assert.equal(result.instanceId, 'account');
  assert.equal(result.callId, 'call');
  for (const change of [
    { from: '2026-02-30T00:00' },
    { from: '2026-11-09T00:00Z' },
    { until: filters.from },
    { limit: '0' },
    { limit: '201' },
    { limit: '1.5' },
    { from: '1969-12-31T23:00' },
  ])
    assert.throws(() => query({ ...filters, ...change }), { code: 'gateway.usageInput' });
  for (const language of ['en', 'zh-Hans', 'la']) {
    const t = translator(language);
    assert.equal(timestamp(undefined, t), t('gatewayMissing'));
    assert.equal(timestamp(0, t), '1970-01-01 00:00:00 UTC');
    assert.equal(word(t, 'estimated'), t('gatewayUsageEstimated'));
    assert.equal(word(t, 'new-native-state'), 'new-native-state');
  }
});
test('usage identity rejects foreign filters, call links, repeated sequence and invalid cursors', async () => {
  let value = { items: [row()], nextSequence: 1 };
  const api = { features, request: async () => value },
    command = { operation: 'usage/query', input: query(filters) };
  assert.deepEqual(await send(api, command), value);
  const changes = [
    (x) => (x.call.consumer = 'foreign'),
    (x) => (x.attempt.callId = 'foreign'),
    (x) => (x.attempt.decision.callId = 'foreign'),
    (x) => (x.attempt.decision.attemptId = 'foreign'),
    (x) => (x.attempt.decision.consumer = 'foreign'),
    (x) => (x.attempt.decision.target.instance.id = 'foreign'),
    (x) => (x.attempt.state = 'uncertain'),
    (x) => (x.attempt.createdAtUnixMs = command.input.untilUnixMs),
  ];
  for (const change of changes) {
    value = { items: [row()] };
    change(value.items[0]);
    await assert.rejects(send(api, command), { code: 'protocol.identity' });
  }
  value = { items: [row()], nextSequence: 2 };
  await assert.rejects(send(api, command), { code: 'protocol.identity' });
  value = { items: [row()] };
  await assert.rejects(send(api, { ...command, input: { ...command.input, afterSequence: 1 } }), {
    code: 'protocol.identity',
  });
});
test('latest query wins and stale success or failure cannot replace a new page', async () => {
  const pending = [],
    api = {
      features,
      request: (_target, input) => new Promise((resolve, reject) => pending.push({ resolve, reject, input })),
    },
    reader = new UsageReader();
  const input = query(filters),
    first = reader.read(api, input);
  input.instanceId = 'edited';
  const second = reader.read(api, { ...query(filters), consumer: 'new' });
  pending[1].resolve({ items: [] });
  assert.equal((await second).query.consumer, 'new');
  pending[0].resolve({ items: [row()] });
  assert.equal(await first, undefined);
  assert.equal(pending[0].input.instanceId, 'account');
  const stale = reader.read(api, query(filters));
  reader.invalidate();
  pending[2].reject(Error('old'));
  assert.equal(await stale, undefined);
  const active = reader.read(api, query(filters));
  pending[3].reject(Error('current'));
  await assert.rejects(active, /current/);
});
