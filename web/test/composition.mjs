import test from 'node:test';
import assert from 'node:assert/strict';
import { compose, countCalls, armWidth, toolGroup } from '../src/features/configuration/composition.ts';

const configs = {
  Routes: [
    {
      Id: 'Esmeralda',
      Revision: 1,
      Candidates: [{ Id: 'main', Priority: 0, Target: { Kind: 'Model', Reference: { Id: 'Esmeralda' } } }],
    },
  ],
  Instances: [
    { Id: 'vLLMLocal', Revision: 2, Driver: 'vLLM', Endpoint: 'http://127.0.0.1:8000', ResourceGroup: 'LocalGPU' },
    { Id: 'InfinityLocal', Revision: 1, Driver: 'openaiEmbeddings', ResourceGroup: 'LocalGPU' },
    { Id: 'RerankLocal', Revision: 1, Driver: 'cohereRerank', ResourceGroup: 'LocalGPU' },
    { Id: 'OllamaLocal', Revision: 1, Driver: 'ollamaEmbed', ResourceGroup: 'LocalCPU' },
  ],
  Bindings: [
    { Id: 'Esmeralda', Revision: 1, Instance: { Id: 'vLLMLocal' }, ProviderModel: 'Old' },
    { Id: 'Esmeralda', Revision: 2, Instance: { Id: 'vLLMLocal' }, ProviderModel: 'Esmeralda' },
  ],
  CapabilityBindings: [
    {
      Id: 'Embed',
      Revision: 1,
      Capability: { Id: 'Text.Embedding' },
      Instance: { Id: 'InfinityLocal' },
      Model: 'bge-m3',
    },
    {
      Id: 'EmbedCpu',
      Revision: 1,
      Capability: { Id: 'Text.Embedding' },
      Instance: { Id: 'OllamaLocal' },
      Model: 'bge-m3',
    },
    {
      Id: 'Rerank',
      Revision: 1,
      Capability: { Id: 'Text.Rerank' },
      Instance: { Id: 'RerankLocal' },
      Model: 'rerank',
    },
  ],
  Agents: [{ Id: 'FileHelper', Revision: 1, ModelRoute: { Id: 'Esmeralda' } }],
  MemoryArchives: [{ Id: 'ProjectOriginals', Revision: 1 }],
  MemorySpaces: [{ Id: 'ProjectMemory', Revision: 1 }],
  Workflows: [{ Id: 'ConditionalDelivery', Revision: 1 }],
  Skills: [{ Id: 'SessionLoop', Revision: 1 }],
};
const recipe = {
  ModelRoute: { Id: 'Esmeralda' },
  CapabilityBindings: { embed: { Id: 'Embed' }, embedCpu: { Id: 'EmbedCpu' } },
  SourceMemory: {
    Bindings: {
      project: {
        Archive: { Id: 'ProjectOriginals' },
        Recall: { Plan: { Rerank: { Id: 'Rerank' } } },
      },
    },
  },
  Memory: { Bindings: { project: { Space: { Id: 'ProjectMemory' } } } },
  Agents: { Bindings: { helper: { Id: 'FileHelper' } } },
  WorkflowBindings: { delivery: { Id: 'ConditionalDelivery' } },
  SkillBindings: { loop: { Id: 'SessionLoop' } },
  Permissions: {
    AllowedTools: ['Read', 'Write', 'Exec', 'StartJob', 'MemoryRead', 'CronList', 'WebSearch', 'GetCurrentTime'],
  },
};

test('the body is the newest revision of the primary binding', () => {
  const map = compose(recipe, configs);
  assert.deepEqual(map.body, {
    missing: false,
    route: 'Esmeralda',
    switchable: [],
    alternatives: [],
    binding: 'Esmeralda',
    target: { kind: 'Model', id: 'Esmeralda' },
    model: 'Esmeralda',
    instance: 'vLLMLocal',
  });
});

test('arms continue to the instances serving their bindings', () => {
  const arms = Object.fromEntries(compose(recipe, configs).arms.map((a) => [a.key, a]));
  assert.equal(arms['capability:embed'].instance, 'InfinityLocal');
  assert.equal(arms['capability:embed'].detail, 'Text.Embedding');
  assert.deepEqual(arms['capability:embed'].target, { kind: 'Capability', id: 'Embed' });
  assert.equal(arms['sourceMemory:project'].instance, 'RerankLocal');
  assert.deepEqual(arms['sourceMemory:project'].target, { kind: 'Capability', id: 'Rerank' });
  assert.equal(arms['agent:helper'].instance, 'vLLMLocal');
  assert.equal(arms['workflow:delivery'].instance, undefined);
  assert.equal(arms.Tools.label, '8');
  assert.deepEqual(
    arms.Tools.tools.map((g) => [g.group, g.names.length]),
    [
      ['Files', 2],
      ['Execution', 2],
      ['Memory', 1],
      ['Schedule', 1],
      ['Web', 1],
      ['Other', 1],
    ],
  );
});

test('instances are grouped by resource group with the body in the middle', () => {
  const map = compose(recipe, configs);
  assert.deepEqual(
    map.shelves.map((s) => [s.group, s.instances.map((n) => n.id)]),
    [
      ['LocalGPU', ['InfinityLocal', 'vLLMLocal', 'RerankLocal']],
      ['LocalCPU', ['OllamaLocal']],
    ],
  );
  const order = map.arms.map((a) => a.key);
  // Arms reaching instances up to the body's own lie left of the split, in instance order.
  const left = order.slice(0, map.split);
  const right = order.slice(map.split);
  assert.ok(left.indexOf('capability:embed') < left.indexOf('agent:helper'));
  assert.ok(right.indexOf('sourceMemory:project') < right.indexOf('capability:embedCpu'));
});

test('a missing reference is marked and the rest is still composed', () => {
  const map = compose({ ...recipe, CapabilityBindings: { ocr: { Id: 'Ocr' } } }, configs);
  const ocr = map.arms.find((a) => a.key === 'capability:ocr');
  assert.equal(ocr.missing, true);
  assert.equal(ocr.instance, undefined);
  assert.equal(map.body.missing, false);
});

test('calls are counted once per call and target', () => {
  const attempt = (call, kind, id) => ({
    Call: { CallId: call },
    Attempt: { Decision: { Target: { Target: { Kind: kind, Reference: { Id: id, Revision: 1 } } } } },
  });
  const counts = countCalls([
    attempt('a', 'Model', 'Esmeralda'),
    attempt('a', 'Model', 'Esmeralda'),
    attempt('b', 'Model', 'Esmeralda'),
    attempt('c', 'Capability', 'Rerank'),
    attempt('d', 'Instance', 'vLLMLocal'),
  ]);
  assert.deepEqual(
    [...counts],
    [
      ['Model:Esmeralda', 2],
      ['Capability:Rerank', 1],
    ],
  );
  assert.equal(armWidth(0), 1.5);
  assert.ok(armWidth(100) > armWidth(10));
  assert.equal(toolGroup('InteractJob'), 'Execution');
});

test('the route the recipe names stands apart from the routes a Session may switch to', () => {
  const route = {
    Id: 'Brain',
    Revision: 2,
    Candidates: [
      {
        Id: 'Esmeralda',
        Target: { Kind: 'Model', Reference: { Id: 'Esmeralda' } },
        Priority: 0,
        Weight: 1,
      },
    ],
  };
  const routed = {
    ...recipe,
    ModelRoute: { Id: 'Brain' },
    ModelSelection: { Routes: ['Brain', 'Other'] },
  };
  const map = compose(routed, { ...configs, Routes: [route] });
  assert.equal(map.body.route, 'Brain');
  assert.deepEqual(map.body.switchable, ['Other']);
  assert.deepEqual(map.body.alternatives, [{ route: 'Other', missing: true }]);
  assert.equal(map.body.binding, 'Esmeralda');
});

test('a draft child follows the current parent and exclusions while listed definitions stay fixed', () => {
  const parent = {
    Agents: { Bindings: { helper: { Id: 'reader' } } },
    Permissions: {
      AllowedTools: ['Grep', 'Read', 'MainOnly', 'AgentStart'],
      NativeTools: [{ Tool: 'search', Driver: 'one' }],
    },
    SkillBindings: { manual: { Id: 'guide' } },
  };
  const reader = { Id: 'reader', Revision: 1, Tools: [], Delegates: [], InheritTools: { Exclude: ['Grep', 'search'] } };
  const resources = {
    ...configs,
    Agents: [reader],
    ToolDefinitions: parent.Permissions.AllowedTools.map((Name) => ({
      Name,
      Attributes: { Scope: Name === 'MainOnly' ? 'Main' : 'Both' },
    })),
  };
  const arm = () => compose(parent, resources).arms.find((a) => a.key === 'agent:helper');
  assert.deepEqual(
    arm().tools.flatMap((g) => g.names),
    ['Read'],
  );
  assert.deepEqual(arm().skills, ['manual']);
  assert.deepEqual(arm().providerTools, []);
  parent.Permissions.AllowedTools = ['Grep'];
  assert.deepEqual(arm().tools, []);
  delete reader.InheritTools;
  reader.Tools = ['Grep'];
  assert.deepEqual(
    arm().tools.flatMap((g) => g.names),
    ['Grep'],
  );
});
