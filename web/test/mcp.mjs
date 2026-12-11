import test from 'node:test';
import assert from 'node:assert/strict';
import { connections, discover } from '../src/features/mcp/client.ts';
import { translator } from '../src/l10n.ts';
import { validate } from '../src/protocol.ts';
import { readFileSync } from 'node:fs';
test('MCP controls require the feature, preserve configured identity and never retry probes', async () => {
  let calls = 0;
  const api = {
    features: [],
    request: async () => {
      calls++;
      return { Items: [] };
    },
  };
  await assert.rejects(connections(api), { code: 'Mcp.Unsupported' });
  assert.equal(calls, 0);
  api.features = ['McpTools'];
  assert.deepEqual(await connections(api), { Items: [] });
  api.request = async (target) => {
    calls++;
    assert.equal(target.path, '/Api/V3/Mcp/configured/Probe');
    assert.equal(target.method, 'POST');
    return { ServerId: 'other', ProtocolVersion: '2025-11-25', Tools: [] };
  };
  await assert.rejects(discover(api, 'configured'), { code: 'Protocol.Invalid' });
  assert.equal(calls, 2);
  api.request = async () => {
    calls++;
    throw Error('interrupted');
  };
  await assert.rejects(discover(api, 'configured'));
  assert.equal(calls, 3);
});
test('MCP credentials cannot appear in connection DTOs and effect receipts have three language labels', () => {
  const item = {
    Id: 'configured',
    Transport: 'Stdio',
    ProtocolVersion: '2025-11-25',
    Workspaces: ['work'],
    Tools: [],
    ActiveConnections: 0,
    MaxConnections: 2,
    TimeoutSeconds: 5,
    State: 'Idle',
  };
  assert.doesNotThrow(() => validate('McpConnectionList', { Items: [item] }));
  assert.throws(() => validate('McpConnectionList', { Items: [{ ...item, Endpoint: 'private' }] }));
  const fixtures = JSON.parse(
    readFileSync(new URL('../../vendor/armillaryProtocolRust/fixtures.json', import.meta.url)),
  );
  for (const name of ['MCP pinned effect preview', 'MCP confirmed effect receipt']) {
    const fixture = fixtures.find((f) => f.Name === name);
    assert.doesNotThrow(() => validate(fixture.Type, fixture.Value));
  }
  for (const lang of ['en', 'zh-Hans', 'la']) {
    const t = translator(lang);
    for (const key of ['mcpTitle', 'mcpPreview', 'mcpReceipt']) assert.notEqual(t(key), key);
  }
});
