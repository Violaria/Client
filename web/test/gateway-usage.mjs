import { mapUsage } from '../src/features/configuration/mapUsage.ts';
import test from 'node:test';
import assert from 'node:assert/strict';
import { query, UsageReader, timestamp, word, tensorUsage } from '../src/features/gateway/usage.ts';
import { send } from '../src/features/gateway/client.ts';
import { translator } from '../src/l10n.ts';
const features = ['ModelGatewayManagement'];
const filters = {
  from: '2026-11-09T00:00',
  until: '2026-11-10T00:00',
  limit: '1',
  instance: 'account',
  consumer: 'Deferent.Generate',
  call: 'call',
  state: 'Settled',
};
function row() {
  return {
    Sequence: 1,
    Call: {
      CallId: 'call',
      Owner: { Kind: 'Host', OperationId: 'example' },
      Consumer: 'Deferent.Generate',
      Purpose: 'Generate',
      RequestDigest: 'a'.repeat(64),
      CreatedAtUnixMs: 1794182400000,
    },
    Attempt: {
      AttemptId: 'attempt',
      CallId: 'call',
      Number: 1,
      State: 'Settled',
      DispatchEvidence: 'ResponseAccepted',
      Decision: {
        CallId: 'call',
        AttemptId: 'attempt',
        Consumer: 'Deferent.Generate',
        Target: {
          Target: { Kind: 'Model', Reference: { Id: 'brain', Revision: 1 } },
          Instance: { Id: 'account', Revision: 1 },
          Driver: 'openaiChat',
          DriverDigest: 'b'.repeat(64),
          Model: 'model',
        },
        SelectionOrdinal: 0,
        Candidates: [{ CandidateId: 'primary', State: 'Selected' }],
        DecidedAtUnixMs: 1794182400000,
      },
      Reservations: [],
      CreatedAtUnixMs: 1794182400000,
    },
  };
}
test('UTC interval is strict, bounded, excludes its end and preserves typed filters', () => {
  const result = query(filters);
  assert.equal(result.FromUnixMs, Date.UTC(2026, 10, 9));
  assert.equal(result.UntilUnixMs, Date.UTC(2026, 10, 10));
  assert.equal(result.InstanceId, 'account');
  assert.equal(result.CallId, 'call');
  for (const change of [
    { from: '2026-02-30T00:00' },
    { from: '2026-11-09T00:00Z' },
    { until: filters.from },
    { limit: '0' },
    { limit: '201' },
    { limit: '1.5' },
    { from: '1969-12-31T23:00' },
  ])
    assert.throws(() => query({ ...filters, ...change }), { code: 'Gateway.UsageInput' });
  for (const language of ['en', 'zh-Hans', 'la']) {
    const t = translator(language);
    assert.equal(timestamp(undefined, t), t('gatewayMissing'));
    assert.equal(timestamp(0, t), '1970-01-01 00:00:00 UTC');
    assert.equal(word(t, 'Estimated'), t('gatewayUsageEstimated'));
    assert.equal(word(t, 'new-native-state'), 'new-native-state');
  }
});
test('usage identity rejects foreign filters, call links, repeated sequence and invalid cursors', async () => {
  let value = { Items: [row()], NextSequence: 1 };
  const api = { features, request: async () => value },
    command = { operation: 'Usage/Query', input: query(filters) };
  assert.deepEqual(await send(api, command), value);
  const changes = [
    (x) => (x.Call.Consumer = 'foreign'),
    (x) => (x.Attempt.CallId = 'foreign'),
    (x) => (x.Attempt.Decision.CallId = 'foreign'),
    (x) => (x.Attempt.Decision.AttemptId = 'foreign'),
    (x) => (x.Attempt.Decision.Consumer = 'foreign'),
    (x) => (x.Attempt.Decision.Target.Instance.Id = 'foreign'),
    (x) => (x.Attempt.State = 'Uncertain'),
    (x) => (x.Attempt.CreatedAtUnixMs = command.input.UntilUnixMs),
  ];
  for (const change of changes) {
    value = { Items: [row()] };
    change(value.Items[0]);
    await assert.rejects(send(api, command), { code: 'Protocol.Identity' });
  }
  value = { Items: [row()], NextSequence: 2 };
  await assert.rejects(send(api, command), { code: 'Protocol.Identity' });
  value = { Items: [row()] };
  await assert.rejects(send(api, { ...command, input: { ...command.input, AfterSequence: 1 } }), {
    code: 'Protocol.Identity',
  });
});
test('latest query wins and stale success or failure cannot replace a new page', async () => {
  const pending = [],
    api = {
      features,
      request: (_target, input) => new Promise((resolve, reject) => pending.push({ resolve, reject, Input: input })),
    },
    reader = new UsageReader();
  const input = query(filters),
    first = reader.read(api, input);
  input.InstanceId = 'edited';
  const second = reader.read(api, { ...query(filters), Consumer: 'new' });
  pending[1].resolve({ Items: [] });
  assert.equal((await second).query.Consumer, 'new');
  pending[0].resolve({ Items: [row()] });
  assert.equal(await first, undefined);
  assert.equal(pending[0].Input.InstanceId, 'account');
  const stale = reader.read(api, query(filters));
  reader.invalidate();
  pending[2].reject(Error('old'));
  assert.equal(await stale, undefined);
  const active = reader.read(api, query(filters));
  pending[3].reject(Error('current'));
  await assert.rejects(active, /current/);
});

test('closing a composition map aborts its read even if a non-final page arrives', async () => {
  const controller = new AbortController();
  const seen = [];
  const api = {
    features,
    async request(target, input, headers, read) {
      seen.push(read.signal);
      controller.abort();
      return {
        Items: Array.from({ length: input.Limit }, (_, i) => {
          const item = row();
          item.Sequence = i + 1;
          item.Attempt.CreatedAtUnixMs = input.FromUnixMs;
          return item;
        }),
        NextSequence: input.Limit,
      };
    },
  };
  await assert.rejects(mapUsage(api, 86400000, controller.signal), { name: 'AbortError' });
  assert.deepEqual(seen, [controller.signal]);
});

test('tensor usage shows the actual request quantity and distinguishes a free local model from a missing price', () => {
  const item = row(),
    t = translator('zh-Hans');
  assert.equal(tensorUsage(item, t), undefined);
  item.Attempt.Decision.Target.Target = { Kind: 'Capability', Capability: { Id: 'Tensor.Infer', Revision: 1 } };
  item.Attempt.Usage = { Quantities: [{ Metric: 'Request', Unit: 'Request', Quantity: '1' }] };
  item.Attempt.Costs = [{ Currency: 'USD', Amount: '0' }];
  assert.equal(tensorUsage(item, t), '调用 × 1 · 0 USD');
  item.Reestimate = { Costs: [{ Currency: 'USD', Amount: '0.02' }] };
  assert.equal(tensorUsage(item, t), '调用 × 1 · 0.02 USD');
  delete item.Reestimate;
  delete item.Attempt.Costs;
  assert.equal(tensorUsage(item, t), '调用 × 1 · —');
  item.Attempt.Usage.Quantities = [];
  assert.equal(tensorUsage(item, t), t('gatewayMissing'));
});
