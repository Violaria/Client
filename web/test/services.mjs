import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  services,
  inferenceGroups,
  providerGroups,
  inferenceServices,
  connections,
} from '../src/features/configuration/services.ts';
import { instanceText } from '../src/features/configuration/instanceName.ts';
const group = (Driver, Id) => ({ Drivers: [Driver], Items: [{ Id, Driver, Revision: 2 }] });
const registry = {
  LanguageModels: group('LanguageDriver', 'chat'),
  SpecializedInference: group('SpecializedDriver', 'ocr'),
  MailAccounts: group('AccountDriver', 'mail'),
  KnowledgeSources: group('DocumentDriver', 'notes'),
};
test('the service directory identifies resources by declared role, independently of product names', async () => {
  const actual = await services({
    request: async (route) => {
      assert.equal(route.path, '/Api/V3/Services');
      return registry;
    },
  });
  assert.deepEqual(
    inferenceServices(actual).map((s) => s.Id),
    ['chat', 'ocr'],
  );
  assert.deepEqual(
    inferenceGroups(actual).flatMap(({ group }) => group.Drivers),
    ['LanguageDriver', 'SpecializedDriver'],
  );
  const all = Object.values(registry).flatMap((g) => g.Items);
  assert.deepEqual(connections(actual.MailAccounts, all), registry.MailAccounts.Items);
  assert.deepEqual(connections(actual.KnowledgeSources, all), registry.KnowledgeSources.Items);
  assert.equal(instanceText('mail', all), 'mail · AccountDriver');
});
test('a directory without inference services has no currency target and never falls back to other resources', async () => {
  const empty = { Drivers: [], Items: [] };
  assert.deepEqual(inferenceServices({ ...registry, LanguageModels: empty, SpecializedInference: empty }), []);
  assert.deepEqual(inferenceServices(undefined), []);
  await assert.rejects(services({ request: async () => ({ Items: [] }) }));
});

test('provider pricing follows specialized-only connections and stays unique for a shared driver', () => {
  const directory = {
    ...registry,
    LanguageModels: { Drivers: ['Dual', 'Cloud'], Items: [] },
    SpecializedInference: { Drivers: [], Items: group('Dual', 'embedding').Items },
  };
  const priced = ['Cloud', 'AccountDriver', 'DocumentDriver'];
  assert.deepEqual(
    providerGroups(directory, priced).map((g) => g.providers),
    [['Cloud'], ['Dual']],
  );
  directory.LanguageModels.Items = group('Dual', 'chat').Items;
  assert.deepEqual(
    providerGroups(directory, priced).map((g) => g.providers),
    [['Cloud', 'Dual']],
  );
});
