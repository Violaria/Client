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
      return { items: [] };
    },
  };
  await assert.rejects(connections(api), { code: 'mcp.unsupported' });
  assert.equal(calls, 0);
  api.features = ['mcpTools'];
  assert.deepEqual(await connections(api), { items: [] });
  api.request = async (target) => {
    calls++;
    assert.equal(target.path, '/api/v2/mcp/configured/probe');
    assert.equal(target.method, 'POST');
    return { serverId: 'other', protocolVersion: '2025-11-25', tools: [] };
  };
  await assert.rejects(discover(api, 'configured'), { code: 'protocol.invalid' });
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
    id: 'configured',
    transport: 'stdio',
    protocolVersion: '2025-11-25',
    workspaces: ['work'],
    tools: [],
    activeConnections: 0,
    maxConnections: 2,
    timeoutSeconds: 5,
    state: 'idle',
  };
  assert.doesNotThrow(() => validate('McpConnectionList', { items: [item] }));
  assert.throws(() => validate('McpConnectionList', { items: [{ ...item, endpoint: 'private' }] }));
  const fixtures = JSON.parse(
    readFileSync(new URL('../../vendor/armillaryProtocolRust/fixtures.json', import.meta.url)),
  );
  for (const name of ['MCP pinned effect preview', 'MCP confirmed effect receipt']) {
    const fixture = fixtures.find((f) => f.name === name);
    assert.doesNotThrow(() => validate(fixture.type, fixture.value));
  }
  for (const lang of ['en', 'zh-Hans', 'la']) {
    const t = translator(lang);
    for (const key of ['mcpTitle', 'mcpPreview', 'mcpReceipt']) assert.notEqual(t(key), key);
  }
});
