import test from 'node:test';
import assert from 'node:assert/strict';
import { GatewayConfigurationKinds } from '@armillary/protocol';
import { CredentialWriter, Publisher, send, list, publication, kinds } from '../src/features/gateway/client.ts';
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

test('recipe route selection preserves auxiliary targets and full native data', async () => {
  const { primaryRoute } = await import('../src/features/gateway/recipe.ts');
  const body = {
    Id: 'r',
    Revision: 2,
    ModelBinding: { Id: 'brain' },
    ModelRoutes: [
      { ModelBinding: { Id: 'brain' }, Route: { Id: 'old' } },
      { ModelBinding: { Id: 'advisor' }, Route: { Id: 'advisor-route' } },
    ],
    extension: { nested: [false, null, 0] },
  };
  const next = primaryRoute(body, { Id: 'pool' });
  assert.deepEqual(next.ModelRoutes, [body.ModelRoutes[1]]);
  assert.deepEqual(next.ModelRoute, { Id: 'pool' });
  assert.equal(Object.hasOwn(next, 'ModelBinding'), false);
  assert.deepEqual(next.extension, body.extension);
  assert.equal(body.ModelRoutes[0].Route.Id, 'old');
  assert.deepEqual(primaryRoute(next, { Id: 'other' }).ModelRoutes, [body.ModelRoutes[1]]);
  const shared = { ...body, ModelBindings: { reviewer: body.ModelBinding } };
  assert.deepEqual(primaryRoute(shared, { Id: 'pool' }).ModelRoutes, body.ModelRoutes);
});
