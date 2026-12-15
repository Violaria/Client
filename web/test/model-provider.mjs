import test from 'node:test';
import assert from 'node:assert/strict';
import { grantableModels, modelAccess } from '../src/features/access/client.ts';
import { bindingFor, suggestedTags } from '../src/features/configuration/roster.ts';

const contract = {
  Model: 'Remote',
  Enabled: true,
  Revision: 7,
  Aliases: [],
  Capabilities: ['Chat', 'Reasoning', 'ImageInput'],
  ContextTokens: 262144,
  MaxOutputTokens: 64000,
  Inputs: ['Tools', 'OutputSchema'],
  Controls: {},
  ControlsDigest: 'a'.repeat(64),
  Terms: [],
};
test('A model key only grants selected routes and call operations', () => {
  assert.throws(() => modelAccess([]));
  assert.deepEqual(modelAccess(['All', 'All']), {
    Scopes: ['Models:Read', 'Calls:Read', 'Calls:Write'],
    Grants: {
      Models: { Kind: 'Ids', Ids: ['All'] },
      Workspaces: { Kind: 'Ids', Ids: [] },
      Recipes: { Kind: 'Ids', Ids: [] },
    },
  });
});
test('Model grants intersect paginated discovery with the principal', async () => {
  const pages = [
    { Items: [{ ...contract, Model: 'Other' }], Next: 'Other' },
    { Items: [contract, { ...contract, Model: 'Hidden', Enabled: false }] },
  ];
  const api = { request: async () => pages.shift() };
  assert.deepEqual(await grantableModels(api, modelAccess(['Remote', 'Hidden'])), ['Remote']);
});
test('A remote binding pins the entire contract without a default output cap', () => {
  const roster = { driver: { Id: 'Armillary' }, modelDetails: { Remote: { Contract: contract } } };
  assert.deepEqual(suggestedTags(roster, 'Remote'), contract.Capabilities);
  const { body } = bindingFor(roster, { Id: 'Host' }, 'Remote', 'Local', ['Chat']);
  assert.deepEqual(body.Capabilities, contract.Capabilities);
  assert.equal(body.MaxOutputTokens, 64000);
  assert.deepEqual(body.Parameters.Contract, contract);
  assert.deepEqual(bindingFor(roster, { Id: 'Host' }, 'Missing', 'Local', ['Chat']), { missing: 'Missing' });
});
