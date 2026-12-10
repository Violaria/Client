import test from 'node:test';
import assert from 'node:assert/strict';
import { GATEWAY_CONFIGURATION_KINDS } from '@armillary/protocol';
import { CredentialWriter, Publisher, send, list, publication, kinds } from '../src/features/gateway/client.ts';
import { Failure } from '../src/protocol.ts';
const features = ['modelGatewayManagement', 'managedModelCredentials'];
const intent = { secretRef: 'managed:test', expectedRevision: 0, operationId: 'stable' };
const receipt = {
  ...intent,
  appliedRevision: 1,
  status: { secretRef: intent.secretRef, configured: true, ready: true, revision: 1, writable: true },
};
delete receipt.expectedRevision;
const instance = {
  kind: 'instances',
  value: {
    id: 'a',
    revision: 1,
    driver: 'native',
    endpoint: 'http://127.0.0.1:9000',
    secretRef: 'managed:test',
    resourceGroup: 'gpu',
    maxConcurrency: 1,
    parameters: { extension: { preserved: ['星', 'ē'] } },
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
  await assert.rejects(send(api, { operation: 'credentials/write', input: { ...intent, value: 'private-key' } }), {
    code: 'gateway.unsupported',
  });
  assert.equal(calls, 0);
  api.features = features;
  api.request = async () => {
    throw new Failure('secret.storage', 'private-key');
  };
  await assert.rejects(
    send(api, { operation: 'credentials/write', input: { ...intent, value: 'private-key' } }),
    (e) => e.code === 'secret.storage' && !String(e).includes('private-key'),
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
      if (lost) throw new Failure('connection.failed', 'lost');
      return receipt;
    },
  };
  await assert.rejects(writer.write(api, intent, 'private-key'));
  assert.deepEqual(writer.pending, intent);
  assert(!JSON.stringify(writer).includes('private-key'));
  await assert.rejects(writer.write(api, { ...intent, operationId: 'new' }, 'private-key'), {
    code: 'gateway.pending',
  });
  assert.equal(seen.length, 1);
  lost = false;
  api.request = async () => ({ ...receipt, operationId: 'foreign' });
  await assert.rejects(writer.write(api, intent, 'private-key'), { code: 'protocol.identity' });
  assert.deepEqual(writer.pending, intent);
  api.request = async (_target, body) => {
    seen.push(structuredClone(body));
    return { ...receipt, status: { ...receipt.status, revision: 3 } };
  };
  assert.equal((await writer.write(api, intent, 'private-key')).status.revision, 3);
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
      commands.push({ path, input: structuredClone(input) });
      if (lost) throw new Failure('connection.failed', 'lost');
      return instance;
    },
  };
  const command = publication('instances', instance.value, 0, 'irrelevant-catalog-key');
  await assert.rejects(publisher.publish(api, command));
  assert.deepEqual(publisher.pending, command);
  lost = false;
  assert.deepEqual(await publisher.publish(api), instance);
  assert.equal(publisher.pending, null);
  assert.equal(commands.length, 2);
  assert.equal(commands[0].path, '/api/v2/gateway/catalog/publish');
  assert.equal(commands[1].path, '/api/v2/gateway/catalog/read');
  assert.deepEqual(commands[0].input.configuration.value.parameters, instance.value.parameters);
});
test('bounded lists reject wrong kind, foreign roster, repeated cursor and unsorted identities', async () => {
  let value = { items: [instance], nextId: 'a' };
  const api = { features, request: async () => value };
  assert.deepEqual(await send(api, { operation: 'catalog/list', input: { kind: 'instances', limit: 1 } }), value);
  value = { items: [instance], nextId: 'wrong' };
  await assert.rejects(send(api, { operation: 'catalog/list', input: { kind: 'instances', limit: 1 } }), {
    code: 'protocol.identity',
  });
  value = { items: [instance] };
  await assert.rejects(send(api, list('bindings')), { code: 'protocol.identity' });
  await assert.rejects(send(api, list('instances', 'a')), { code: 'protocol.identity' });
  value = { items: [{ ...instance, value: { ...instance.value, id: 'b' } }, instance] };
  await assert.rejects(send(api, list('instances')), { code: 'protocol.identity' });
});
test('instance policies are listed, read back and published under their registered kind', async () => {
  const policy = {
    kind: 'instancePolicies',
    value: { id: 'a', revision: 1, instance: { id: 'a', revision: 1 }, enabled: true, locality: 'local' },
  };
  const requests = [];
  let answer = { items: [policy] };
  const api = {
    features,
    request: async ({ path }, input) => {
      requests.push({ path, input: structuredClone(input) });
      return answer;
    },
  };
  assert.deepEqual(await send(api, list('instancePolicies')), answer);
  answer = policy;
  assert.deepEqual(await send(api, publication('instancePolicies', policy.value, 0, 'operation')), policy);
  assert.deepEqual(requests, [
    { path: '/api/v2/gateway/configurations/list', input: { kind: 'instancePolicies', limit: 50 } },
    {
      path: '/api/v2/gateway/configurations/publish',
      input: { expectedRevision: 0, configuration: policy, operationId: 'operation' },
    },
  ]);
  // The gateway's own kinds have no `instances`: that name belongs to the backend instances of the catalog.
  answer = { items: [{ ...policy, kind: 'instances' }] };
  await assert.rejects(send(api, list('instancePolicies')), { code: 'protocol.invalid' });
  await assert.rejects(send(api, { operation: 'configurations/list', input: { kind: 'instances', limit: 1 } }), {
    code: 'request.invalid',
  });
  assert.equal(requests.length, 3);
});
test('the page offers the catalog kinds and then every registered gateway kind', () => {
  const registered = GATEWAY_CONFIGURATION_KINDS.map(([kind]) => kind);
  assert.deepEqual(kinds.slice(-registered.length), registered);
  assert.deepEqual([...kinds.slice(0, -registered.length)].sort(), [
    'bindings',
    'capabilities',
    'capabilityBindings',
    'instances',
    'recipes',
  ]);
  for (const kind of kinds) assert.match(list(kind).operation, /^(catalog|configurations)\/list$/);
  for (const kind of registered) assert.equal(list(kind).operation, 'configurations/list');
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
  await assert.rejects(writer.write(api, intent, 'private-key'), { code: 'gateway.pending' });
  finish(receipt);
  await first;
  assert.equal(writer.busy, false);
});

test('recipe route selection preserves auxiliary targets and full native data', async () => {
  const { primaryRoute } = await import('../src/features/gateway/recipe.ts');
  const body = {
    id: 'r',
    revision: 2,
    modelBinding: { id: 'brain', revision: 1 },
    modelRoutes: [
      { modelBinding: { id: 'brain', revision: 1 }, route: { id: 'old', revision: 1 } },
      { modelBinding: { id: 'advisor', revision: 3 }, route: { id: 'advisor-route', revision: 5 } },
    ],
    extension: { nested: [false, null, 0] },
  };
  const next = primaryRoute(body, { id: 'pool', revision: 4 });
  assert.deepEqual(next.modelRoutes, [
    body.modelRoutes[1],
    { modelBinding: body.modelBinding, route: { id: 'pool', revision: 4 } },
  ]);
  assert.deepEqual(next.extension, body.extension);
  assert.equal(body.modelRoutes[0].route.id, 'old');
  assert.deepEqual(primaryRoute(next).modelRoutes, [body.modelRoutes[1]]);
  assert(
    !Object.hasOwn(
      primaryRoute({ modelBinding: body.modelBinding, modelRoutes: [body.modelRoutes[0]] }),
      'modelRoutes',
    ),
  );
  assert.throws(() => primaryRoute({ modelRoutes: [] }), { code: 'config.input' });
});
