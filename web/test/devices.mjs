import test from 'node:test';
import assert from 'node:assert/strict';
import { connections, issuePairing, listSandboxes, revokePairing } from '../src/features/devices/client.ts';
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
