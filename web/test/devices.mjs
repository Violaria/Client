import test from 'node:test';
import assert from 'node:assert/strict';
import { connections, issuePairing, revokePairing, readScreen } from '../src/features/devices/client.ts';
import { listSandboxes } from '../src/features/sandboxes/client.ts';
import { platformName, renameProblem, shownOrder } from '../src/features/devices/names.ts';

const devices = [
  { Id: 'a', Number: 3, Name: 'LILIES', Online: false },
  { Id: 'b', Number: 1, Name: 'DESKTOP', Online: true },
  { Id: 'c', Number: 2, Name: 'DESKTOP-2', Online: false },
];

test('a device takes a name that no other device of the principal has', () => {
  assert.equal(renameProblem(devices, 'a', '书房'), undefined);
  assert.equal(renameProblem(devices, 'a', '  书房 '), undefined);
  assert.equal(renameProblem(devices, 'a', 'DESKTOP'), 'taken');
  assert.equal(renameProblem(devices, 'a', ' DESKTOP-2 '), 'taken');
  // Names are compared exactly, as the Host compares them.
  assert.equal(renameProblem(devices, 'a', 'desktop'), undefined);
});

test('an empty or unchanged name renames nothing', () => {
  assert.equal(renameProblem(devices, 'a', ''), 'empty');
  assert.equal(renameProblem(devices, 'a', '   '), 'empty');
  assert.equal(renameProblem(devices, 'a', 'LILIES'), 'unchanged');
  assert.equal(renameProblem(devices, 'a', ' LILIES '), 'unchanged');
});

test('platforms are spelled as their makers spell them', () => {
  assert.equal(platformName('Macos'), 'macOS');
  assert.equal(platformName('Windows'), 'Windows');
  assert.equal(platformName('Linux'), 'Linux');
});

test('devices are shown in the order of their numbers', () => {
  assert.deepEqual(
    shownOrder(devices).map((device) => device.Id),
    ['b', 'c', 'a'],
  );
});

test('old hosts and operators without principal access never query the inventory', async () => {
  const request = () => assert.fail('unexpected inventory read');
  assert.deepEqual(await listSandboxes({ features: [], holds: () => true, request }), []);
  assert.deepEqual(await listSandboxes({ features: ['SandboxInventory'], holds: () => false, request }), []);
});

test('observed guests use a separate read route with a closed summary', async () => {
  const guest = { Id: 'vm', Name: 'Sandbox', PrincipalId: 'Guest', Connection: 'Online' };
  const api = {
    features: ['SandboxInventory'],
    holds: (scope) => scope === 'Principals:Read',
    request(route) {
      assert.equal(route.operation, 'ListSandboxes');
      assert.equal(route.path, '/Api/V3/Sandboxes');
      return { Items: [guest] };
    },
  };
  assert.deepEqual(await listSandboxes(api), [guest]);
  guest.DeviceId = 'private';
  await assert.rejects(listSandboxes(api));
});

const grantId = '0123456789abcdef';
const dummy = 'arm_pair_' + grantId + '_' + '0'.repeat(64);
function pairing(Target) {
  return {
    PairingId: grantId,
    HostId: '12345678-1234-1234-1234-123456789012',
    Target,
    Credential: dummy,
    ExpiresAt: '2030-01-01T00:00:00Z',
  };
}

test('pairing binds new or rejoin purpose and only the public selector goes in a route', async () => {
  const calls = [];
  const api = {
    async request(route, body) {
      calls.push([route, body]);
      return body ? pairing(body) : { PairingId: grantId };
    },
  };
  assert.equal((await issuePairing(api)).Credential, dummy);
  const grant = await issuePairing(api, 'node');
  await revokePairing(api, grant.PairingId);
  assert.deepEqual(
    calls.map(([route, body]) => [route.operation, body]),
    [
      ['IssueDevicePairing', { Purpose: 'New' }],
      ['IssueDevicePairing', { Purpose: 'Rejoin', Rejoin: 'node' }],
      ['RevokeDevicePairing', undefined],
    ],
  );
  assert.ok(calls[2][0].path.endsWith('/' + grantId));
  assert.ok(!JSON.stringify(calls).includes(dummy));
  await assert.rejects(revokePairing(api, dummy));
  assert.equal(calls.length, 3);
});
test('wrong selectors, targets and invalid grants fail without echoing credentials', async () => {
  for (const reply of [
    pairing({ Purpose: 'New' }),
    { ...pairing({ Purpose: 'Rejoin', Rejoin: 'node' }), PairingId: 'a'.repeat(16) },
    { ...pairing({ Purpose: 'Rejoin', Rejoin: 'node' }), Extra: dummy },
  ]) {
    await assert.rejects(
      issuePairing({ request: async () => reply }, 'node'),
      (error) => error.code === 'Protocol.Invalid' && !String(error).includes(dummy),
    );
  }
  await assert.rejects(revokePairing({ request: async () => ({ PairingId: 'a'.repeat(16) }) }, grantId));
});

test('the management snapshot requires negotiated evidence and never accepts credentials', async () => {
  const sample = {
    DeviceId: 'node',
    Carrier: 'WebSocket',
    TlsVersion: '1.3',
    KeyExchange: 'X25519MLKEM768',
    ProofSent: true,
  };
  const answer = (change) =>
    connections({
      request: async (route) => {
        assert.equal(route.operation, 'ListDeviceConnections');
        return {
          HostId: pairing({ Purpose: 'New' }).HostId,
          Bind: '127.0.0.1:8443',
          Items: [{ ...sample, ...change }],
        };
      },
    });
  assert.deepEqual((await answer({})).Items, [sample]);
  for (const invalid of [{ ProofSent: false }, { KeyExchange: 'X25519' }, { Credential: dummy }])
    await assert.rejects(answer(invalid));
});

import { togglePhone, phoneState, directoryControl } from '../src/features/devices/phones.ts';
test('phone-only grants stay exact and revocation does not add generic device abilities', () => {
  const toggle = (grants, id, action) => togglePhone(grants, id, 'phone', 'org.armillary.fixture', action);
  assert.deepEqual(toggle([], '*', 'Tap'), []);
  const old = [{ Device: '*', Abilities: ['Shell'] }];
  const first = toggle(old, 'node', 'Observe');
  assert.deepEqual(first[1], {
    Device: 'node',
    Abilities: [],
    Phones: [{ PhoneId: 'phone', Applications: [{ Package: 'org.armillary.fixture', Actions: ['Observe'] }] }],
  });
  const next = toggle(first, 'node', 'Tap');
  assert.deepEqual(toggle(next, 'node', 'Tap'), first);
  assert.deepEqual(toggle(first, 'node', 'Observe'), old);
  assert.equal(phoneState({ Online: false }, { State: 'Connected' }), 'deviceOffline');
  assert.equal(phoneState({ Online: true }, { State: 'Human' }), 'devicePhoneHuman');
});

test('ready from a node does not override a blocked phone directory entry', () => {
  const ready = { Control: 'Ready', Binding: 'Active', Outcome: 'None', Phone: { State: 'Connected' } };
  assert.equal(directoryControl(ready, true), 'Ready');
  assert.equal(directoryControl(ready, false), undefined);
  for (const blocked of [
    { Outcome: 'Unknown' },
    { Outcome: 'Pending' },
    { Binding: 'Frozen' },
    { Binding: 'Retired' },
    { Phone: { State: 'Offline' } },
  ]) {
    assert.equal(directoryControl({ ...ready, ...blocked }, true), undefined);
  }
  assert.equal(directoryControl({ ...ready, Outcome: 'Unknown', Control: 'Human' }, true), 'Human');
});

import { currentTerminals, pendingKey, readChanges, saveChanges } from '../src/features/devices/phoneDirectory.ts';

test('only completed removals leave the current mobile list', () => {
  const items = ['Active', 'Retired', 'Unavailable', 'Frozen'].map((Binding) => ({ Binding }));
  assert.deepEqual(currentTerminals(items), [items[0], items[2], items[3]]);
  assert.equal(currentTerminals([items[1]]).length, 0);
  assert.equal(items.length, 4);
});

test('a frozen phone change survives reload in its original tab, principal, host and key only', () => {
  const store = new Map();
  const before = Object.getOwnPropertyDescriptor(globalThis, 'sessionStorage');
  Object.defineProperty(globalThis, 'sessionStorage', {
    configurable: true,
    value: { getItem: (k) => store.get(k), setItem: (k, v) => store.set(k, v), removeItem: (k) => store.delete(k) },
  });
  try {
    const scope = (hostId, Id, KeyId, allowed = true) =>
      pendingKey({
        hostId,
        identity: { Principal: { Id }, Credential: { Kind: 'Browser', KeyId } },
        holds: () => allowed,
      });
    const request = {
      op: 'RebindPhone',
      id: 'b'.repeat(64),
      body: { RequestId: '12345678-1234-4abc-8123-123456789012', Token: 'a'.repeat(64), BindingRevision: 1 },
    };
    const key = scope('h', 'p', 'k');
    saveChanges(key, [request]);
    assert.deepEqual(readChanges(key), [request]);
    for (const other of [
      scope('other', 'p', 'k'),
      scope('h', 'other', 'k'),
      scope('h', 'p', 'other'),
      scope('h', 'p', 'k', false),
    ])
      assert.deepEqual(readChanges(other), []);
    saveChanges(key, []);
    assert.equal(store.size, 0);
    store.set(key, '[{"op":"Other","body":{}}]');
    assert.deepEqual(readChanges(key), []);
  } finally {
    if (before) Object.defineProperty(globalThis, 'sessionStorage', before);
    else delete globalThis.sessionStorage;
  }
});

import { inspectControl, requestControl } from '../src/features/devices/client.ts';
test('handoff recovery sends only inspections and verifies the terminal', async () => {
  const PhoneId = 'a'.repeat(64);
  const operations = [];
  const api = {
    async request(_, body) {
      operations.push(body);
      if (operations.length === 1) throw new Error('connection changing');
      return { PhoneId, State: 'Human', Version: 'b'.repeat(64), ScreenUrl: 'https://screen.example/view' };
    },
  };
  const controller = new AbortController();
  const view = await inspectControl(api, PhoneId, controller.signal);
  assert.equal(view.State, 'Human');
  assert.deepEqual(operations, Array(2).fill({ PhoneId, Operation: 'Inspect' }));
  controller.abort();
  await assert.rejects(inspectControl(api, PhoneId, controller.signal));
  assert.equal(operations.length, 2);
});

test('live frames bypass the HTTP cache queue for identical screen URLs', async (t) => {
  const { Api } = await import('../src/api.ts');
  const api = new Api();
  t.mock.method(globalThis, 'fetch', async (path, options) => {
    assert.equal(options.cache, 'no-store');
    return Response.json({ BindingRevision: 3, Jpeg: '/9j/AA==' });
  });
  assert.equal(
    await readScreen(api, 'a'.repeat(64), 3, new AbortController().signal),
    'data:image/jpeg;base64,/9j/AA==',
  );
});

test('watch only reads the screen and refuses frames for another binding', async () => {
  const id = 'a'.repeat(64);
  const signal = new AbortController().signal;
  const api = {
    async request(target, body, _, policy) {
      assert.equal(target.method, 'GET');
      assert.equal(target.path, '/Api/V3/Phones/' + id + '/Screen');
      assert.equal(body, undefined);
      assert.equal(policy.signal, signal);
      return { BindingRevision: 3, Jpeg: '/9j/AA==' };
    },
  };
  assert.equal(await readScreen(api, id, 3, signal), 'data:image/jpeg;base64,/9j/AA==');
  await assert.rejects(() => readScreen(api, id, 4, signal), { code: 'Phone.Stale' });
});

test('one takeover click checks the live version, writes once and recovers by inspection only', async () => {
  const PhoneId = 'a'.repeat(64);
  const Version = 'b'.repeat(64);
  for (const state of ['Ready', 'Busy', 'Paused', 'Human', 'Review', 'Local']) {
    const calls = [];
    const allowed = ['Ready', 'Busy', 'Paused'].includes(state);
    const api = {
      async request(_, body) {
        calls.push(body);
        if (body.Operation === 'Takeover') throw new Error('lost receipt');
        return { PhoneId, Version, State: calls.length === 1 ? state : 'Human' };
      },
    };
    let sent = 0;
    const result = await requestControl(api, PhoneId, 'Takeover', new AbortController().signal, () => sent++);
    const inspect = { PhoneId, Operation: 'Inspect' };
    assert.deepEqual(calls, allowed ? [inspect, { PhoneId, Operation: 'Takeover', Version }, inspect] : [inspect]);
    assert.equal(sent, allowed ? 1 : 0);
    assert.equal(result.State, allowed ? 'Human' : state);
  }
});

test('closing while inspecting prevents a takeover, and resume never releases a human session', async () => {
  const PhoneId = 'a'.repeat(64);
  const controller = new AbortController();
  for (const action of ['Resume', 'Takeover']) {
    const api = {
      async request(_, body) {
        assert.equal(body.Operation, 'Inspect');
        if (action === 'Takeover') controller.abort();
        return { PhoneId, State: action === 'Resume' ? 'Human' : 'Ready', Version: 'b'.repeat(64) };
      },
    };
    const run = requestControl(api, PhoneId, action, controller.signal, () => assert.fail('unexpected write'));
    if (action === 'Resume') assert.equal((await run).State, 'Human');
    else await assert.rejects(run, { name: 'AbortError' });
  }
});

test('mobile viewing bounds overlapping reads, discards late frames and stops on binding loss', async () => {
  const { watchScreen } = await import('../src/features/devices/client.ts');
  const requests = [];
  const shown = [];
  let failures = 0;
  const api = {
    request(_, body, headers, { signal }) {
      return new Promise((resolve) => requests.push({ resolve, signal }));
    },
  };
  const stop = watchScreen(
    api,
    'a'.repeat(64),
    3,
    (url) => shown.push(url),
    () => failures++,
  );
  try {
    await new Promise((resolve) => setTimeout(resolve, 250));
    assert.equal(requests.length, 2);
    requests[1].resolve({ BindingRevision: 3, Jpeg: '/9j/Ag==' });
    requests[0].resolve({ BindingRevision: 3, Jpeg: '/9j/AQ==' });
    await new Promise((resolve) => setTimeout(resolve, 150));
    assert.deepEqual(shown, ['data:image/jpeg;base64,/9j/Ag==']);
    requests[2].resolve({ BindingRevision: 4, Jpeg: '/9j/Aw==' });
    await new Promise((resolve) => setImmediate(resolve));
    assert.equal(failures, 1);
    assert.ok(requests.every((r) => r.signal.aborted));
  } finally {
    stop();
  }
});
