import test from 'node:test';
import assert from 'node:assert/strict';
import { loadCatalog } from '../src/features/configuration/catalog.ts';

function reader() {
  const reads = [];
  const group = { Drivers: [], Items: [] };
  const api = {
    features: ['ModelGatewayManagement', 'WorkflowComposition', 'NamedRecipeBranches'],
    holds: () => true,
    async request(target) {
      reads.push(target.path);
      if (target.operation === 'ListServices')
        return { LanguageModels: group, SpecializedInference: group, KnowledgeSources: group, MailAccounts: group };
      if (target.operation === 'ToolDefinitions') return [];
      if (target.operation === 'ListConfig') return [];
      return { Items: [] };
    },
  };
  return { reads, api };
}

test('the instance catalog requests only the gallery and model editing dependencies', async () => {
  const { api, reads } = reader();
  await loadCatalog(api, true, new AbortController().signal);
  assert.deepEqual(
    reads.sort(),
    [
      'Services',
      'Drivers',
      'Config/Instances',
      'Config/Bindings',
      'Config/Capabilities',
      'Config/CapabilityBindings',
      'Gateway/Configurations/List',
    ]
      .map((name) => '/Api/V3/' + name)
      .sort(),
  );
});

test('route paging starts alongside recipe lists and preserves recipe references', async () => {
  const { api, reads } = reader();
  const catalog = loadCatalog(api, false, new AbortController().signal);
  for (const name of [
    'Config/Recipes',
    'Config/RecipeFamilies',
    'Config/Prompts',
    'WorkflowNodes',
    'Gateway/Configurations/List',
  ]) {
    assert.ok(reads.includes('/Api/V3/' + name), name);
  }
  await catalog;
});

test('new subagents inherit and inherited permissions are exclusive', async () => {
  const { initialConfig, configurationIssues } = await import('../src/features/configuration/schema.ts');
  const draft = initialConfig('Agents');
  assert.deepEqual(draft.InheritTools, {});
  assert.deepEqual(draft.Tools, []);
  const catalog = { configs: { Prompts: [] } };
  for (const patch of [{ Tools: ['Read'] }, { NativeTools: [] }, { SkillAliases: [] }])
    assert.ok(configurationIssues('Agents', { ...draft, ...patch }, catalog).some((p) => p[0] === 'Tools'));
  for (const Exclude of [['Read', 'Read'], ['bad name']])
    assert.ok(
      configurationIssues('Agents', { ...draft, InheritTools: { Exclude } }, catalog).some(
        (p) => p[0] === 'InheritTools',
      ),
    );
});
