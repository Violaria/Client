import test from 'node:test';
import assert from 'node:assert/strict';
import { GatewayConfigurationKinds } from '@armillary/protocol';
import {
  activeRate,
  CredentialWriter,
  Publisher,
  send,
  list,
  publication,
  kinds,
} from '../src/features/gateway/client.ts';
import { Failure } from '../src/protocol.ts';
const features = ['ModelGatewayManagement', 'ManagedModelCredentials'];
const intent = { secretRef: 'managed:test', expectedRevision: 0, operationId: 'stable' };
const receipt = {
  SecretRef: intent.secretRef,
  OperationId: intent.operationId,
  AppliedRevision: 1,
  Status: { SecretRef: intent.secretRef, Configured: true, Ready: true, Revision: 1, Writable: true },
};
const instance = {
  Kind: 'Instances',
  Value: {
    Id: 'a',
    Revision: 1,
    Driver: 'native',
    Endpoint: 'http://127.0.0.1:9000',
    SecretRef: 'managed:test',
    ResourceGroup: 'gpu',
    MaxConcurrency: 1,
    Parameters: { extension: { preserved: ['星', 'ē'] } },
  },
};
test('managed credentials feature is checked before sending and error payloads cannot echo credentials', async () => {
  let calls = 0;
  const api = {
    features: [],
    request: async () => {
      calls++;
    },
  };
  await assert.rejects(
    send(api, {
      operation: 'Credentials/Write',
      input: { SecretRef: 'managed:test', ExpectedRevision: 0, OperationId: 'stable', Value: 'private-key' },
    }),
    {
      code: 'Gateway.Unsupported',
    },
  );
  assert.equal(calls, 0);
  api.features = features;
  api.request = async () => {
    throw new Failure('Secret.Storage', 'private-key');
  };
  await assert.rejects(
    send(api, {
      operation: 'Credentials/Write',
      input: { SecretRef: 'managed:test', ExpectedRevision: 0, OperationId: 'stable', Value: 'private-key' },
    }),
    (e) => e.code === 'Secret.Storage' && !String(e).includes('private-key'),
  );
});
test('credential retry keeps only original intent metadata and refuses different intent or receipt', async () => {
  const writer = new CredentialWriter(),
    seen = [];
  let lost = true;
  const api = {
    features,
    request: async (_target, body) => {
      seen.push(structuredClone(body));
      if (lost) throw new Failure('Connection.Failed', 'lost');
      return receipt;
    },
  };
  await assert.rejects(writer.write(api, intent, 'private-key'));
  assert.deepEqual(writer.pending, intent);
  assert(!JSON.stringify(writer).includes('private-key'));
  await assert.rejects(writer.write(api, { ...intent, operationId: 'new' }, 'private-key'), {
    code: 'Gateway.Pending',
  });
  assert.equal(seen.length, 1);
  lost = false;
  api.request = async () => ({ ...receipt, OperationId: 'foreign' });
  await assert.rejects(writer.write(api, intent, 'private-key'), { code: 'Protocol.Identity' });
  assert.deepEqual(writer.pending, intent);
  api.request = async (_target, body) => {
    seen.push(structuredClone(body));
    return { ...receipt, Status: { ...receipt.Status, Revision: 3 } };
  };
  assert.equal((await writer.write(api, intent, 'private-key')).Status.Revision, 3);
  assert.equal(writer.pending, null);
  assert.deepEqual(seen[0], seen[1]);
});
test('native catalog lost-response recovery reads the exact accepted native JSON without reposting', async () => {
  const publisher = new Publisher(),
    commands = [];
  let lost = true;
  const api = {
    features,
    request: async ({ path }, input) => {
      commands.push({ Path: path, Input: structuredClone(input) });
      if (lost) throw new Failure('Connection.Failed', 'lost');
      return instance;
    },
  };
  const command = publication('Instances', instance.Value, 0, 'irrelevant-catalog-key');
  await assert.rejects(publisher.publish(api, command));
  assert.deepEqual(publisher.pending, command);
  lost = false;
  assert.deepEqual(await publisher.publish(api), instance);
  assert.equal(publisher.pending, null);
  assert.equal(commands.length, 2);
  assert.equal(commands[0].Path, '/Api/V3/Gateway/Catalog/Publish');
  assert.equal(commands[1].Path, '/Api/V3/Gateway/Catalog/Read');
  assert.deepEqual(commands[0].Input.Configuration.Value.Parameters, instance.Value.Parameters);
});
test('bounded lists reject wrong kind, foreign roster, repeated cursor and unsorted identities', async () => {
  let value = { Items: [instance], NextId: 'a' };
  const api = { features, request: async () => value };
  assert.deepEqual(await send(api, { operation: 'Catalog/List', input: { Kind: 'Instances', Limit: 1 } }), value);
  value = { Items: [instance], NextId: 'wrong' };
  await assert.rejects(send(api, { operation: 'Catalog/List', input: { Kind: 'Instances', Limit: 1 } }), {
    code: 'Protocol.Identity',
  });
  value = { Items: [instance] };
  await assert.rejects(send(api, list('Bindings')), { code: 'Protocol.Identity' });
  await assert.rejects(send(api, list('Instances', 'a')), { code: 'Protocol.Identity' });
  value = { Items: [{ ...instance, Value: { ...instance.Value, Id: 'b' } }, instance] };
  await assert.rejects(send(api, list('Instances')), { code: 'Protocol.Identity' });
});
test('instance policies are listed, read back and published under their registered kind', async () => {
  const policy = {
    Kind: 'InstancePolicies',
    Value: { Id: 'a', Revision: 1, Instance: { Id: 'a' }, Enabled: true },
  };
  const requests = [];
  let answer = { Items: [policy] };
  const api = {
    features,
    request: async ({ path }, input) => {
      requests.push({ Path: path, Input: structuredClone(input) });
      return answer;
    },
  };
  assert.deepEqual(await send(api, list('InstancePolicies')), answer);
  answer = policy;
  assert.deepEqual(await send(api, publication('InstancePolicies', policy.Value, 0, 'operation')), policy);
  assert.deepEqual(requests, [
    { Path: '/Api/V3/Gateway/Configurations/List', Input: { Kind: 'InstancePolicies', Limit: 50 } },
    {
      Path: '/Api/V3/Gateway/Configurations/Publish',
      Input: { ExpectedRevision: 0, Configuration: policy, OperationId: 'operation' },
    },
  ]);
  // The gateway's own kinds have no `instances`: that name belongs to the backend instances of the catalog.
  answer = { Items: [{ ...policy, Kind: 'Instances' }] };
  await assert.rejects(send(api, list('InstancePolicies')), { code: 'Protocol.Invalid' });
  await assert.rejects(send(api, { operation: 'Configurations/List', input: { Kind: 'Instances', Limit: 1 } }), {
    code: 'Request.Invalid',
  });
  assert.equal(requests.length, 3);
});
test('the page offers the catalog kinds and then every registered gateway kind', () => {
  const registered = GatewayConfigurationKinds.map(([kind]) => kind);
  assert.deepEqual(kinds.slice(-registered.length), registered);
  assert.deepEqual([...kinds.slice(0, -registered.length)].sort(), [
    'Bindings',
    'Capabilities',
    'CapabilityBindings',
    'Instances',
    'Recipes',
  ]);
  for (const kind of kinds) assert.match(list(kind).operation, /^(Catalog|Configurations)\/List$/);
  for (const kind of registered) assert.equal(list(kind).operation, 'Configurations/List');
});
test('same-tab duplicate credential submission is fenced while a response is pending', async () => {
  let finish;
  const api = {
      features,
      request: () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    },
    writer = new CredentialWriter();
  const first = writer.write(api, intent, 'private-key');
  await assert.rejects(writer.write(api, intent, 'private-key'), { code: 'Gateway.Pending' });
  finish(receipt);
  await first;
  assert.equal(writer.busy, false);
});

test('monthly balances match the group and limit and retain exact amounts', async () => {
  const { monthlyBudgets } = await import('../src/features/gateway/routing.ts');
  const limit = {
    Id: 'month',
    Calendar: 'Month',
    Metric: 'Cost',
    Unit: 'Currency',
    Currency: 'GBP',
    TimeZone: 'Europe/London',
  };
  const amount = { Group: 'shared', LimitId: 'month', Used: '0.000000000000000001', Held: '2', Remaining: '0' };
  const rows = monthlyBudgets(
    [
      { Id: 'shared', Limits: [limit] },
      { Id: 'other', Limits: [limit] },
    ],
    [{ ...amount, PeriodStartUnixMs: 1, PeriodEndUnixMs: 2 }],
  );
  assert.equal(rows[0].balance.Used, amount.Used);
  assert.equal(rows[1].balance, undefined);
});

test('model changes distinguish a read-only preview from the confirmed target and digest', async () => {
  const input = {
    Source: { Id: 'Old', Revision: 1 },
    Routes: [{ Id: 'Stable', Revision: 4 }],
    Target: 'New',
    ProviderModel: 'next',
  };
  const preview = {
    Digest: 'a'.repeat(64),
    Applied: false,
    Prices: [],
    Impact: [],
    Target: {
      Id: 'New',
      Revision: 2,
      Instance: { Id: 'service' },
      ProviderModel: 'next',
      Capabilities: ['Chat'],
      ContextTokens: 8192,
      MaxOutputTokens: 512,
      Parameters: {},
    },
  };
  const query = (value, request = input) =>
    send(
      {
        features,
        request: async (route) => {
          assert.equal(route.path, '/Api/V3/Gateway/Models/Change');
          return value;
        },
      },
      { operation: 'Models/Change', input: request },
    );
  assert.equal((await query(preview)).Applied, false);
  const confirm = { ...input, Confirm: preview.Digest };
  await assert.rejects(query(preview, confirm), { code: 'Protocol.Identity' });
  await assert.rejects(query({ ...preview, Target: { ...preview.Target, ProviderModel: 'other' } }), {
    code: 'Protocol.Identity',
  });
  await assert.rejects(query({ ...preview, Applied: true, Digest: 'b'.repeat(64) }, confirm), {
    code: 'Protocol.Identity',
  });
  assert.equal((await query({ ...preview, Applied: true }, confirm)).Applied, true);
});

test('rate readings retain scope and policy and cannot repeat a page', async () => {
  const reading = {
    Scope: 'Instance',
    Id: 'a',
    Policy: { Id: 'shared', Revision: 2 },
    Rate: { Concurrent: 4 },
    Usage: { Concurrent: 3, RequestsPerMinute: 10, InputTokensPerMinute: 60, OutputTokensPerMinute: 70 },
  };
  const command = { operation: 'Rates/List', input: { Offset: 0, Limit: 1 } };
  const request = async () => ({ Items: [reading], Next: 1 });
  assert.deepEqual((await send({ features, request }, command)).Items, [reading]);
  await assert.rejects(
    send({ features, request: async () => ({ Items: [reading], Next: 3 }) }, command),
    (e) => e.code === 'Protocol.Identity',
  );
});

test('active rate lookup isolates the selected policy, instance and principal across pages', async () => {
  const policy = { Id: 'policy', Revision: 2 };
  const current = {
    Scope: 'Instance',
    Id: 'a',
    Policy: policy,
    Rate: { Concurrent: 4 },
    Usage: { Concurrent: 1, RequestsPerMinute: 2, InputTokensPerMinute: 20, OutputTokensPerMinute: 10 },
  };
  const principal = { Scope: 'Principal', Id: 'a', Rate: current.Rate, Usage: current.Usage };
  const other = [
    principal,
    { ...current, Id: 'b' },
    { ...current, Policy: { ...policy, Revision: 1 } },
    { ...current, Policy: { ...policy, Id: 'other' } },
  ];
  const pages = [];
  const api = {
    features,
    request: async (_, input) => {
      pages.push(input.Offset);
      return input.Offset === 0 ? { Items: other, Next: other.length } : { Items: [current] };
    },
  };
  const controller = new AbortController();
  assert.deepEqual(await activeRate(api, 'a', policy, controller.signal), current);
  assert.deepEqual(await activeRate(api, 'a', undefined, controller.signal), principal);
  assert.equal(await activeRate(api, 'missing', policy, controller.signal), undefined);
  controller.abort();
  assert.equal(await activeRate(api, 'a', policy, controller.signal), undefined);
  assert.deepEqual(pages, [0, 4, 0, 0, 4]);
});
