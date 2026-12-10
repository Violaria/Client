import test from 'node:test';
import assert from 'node:assert/strict';
import { compose, countCalls, armWidth, toolGroup } from '../src/features/configuration/composition.ts';

const configs = {
  instances: [
    { id: 'vLLMLocal', revision: 2, driver: 'vLLM', endpoint: 'http://127.0.0.1:8000', resourceGroup: 'LocalGPU' },
    { id: 'InfinityLocal', revision: 1, driver: 'openaiEmbeddings', resourceGroup: 'LocalGPU' },
    { id: 'RerankLocal', revision: 1, driver: 'cohereRerank', resourceGroup: 'LocalGPU' },
    { id: 'OllamaLocal', revision: 1, driver: 'ollamaEmbed', resourceGroup: 'LocalCPU' },
  ],
  bindings: [
    { id: 'Esmeralda', revision: 1, instance: { id: 'vLLMLocal', revision: 1 }, providerModel: 'Old' },
    { id: 'Esmeralda', revision: 2, instance: { id: 'vLLMLocal', revision: 2 }, providerModel: 'Esmeralda' },
  ],
  capabilityBindings: [
    {
      id: 'Embed',
      revision: 1,
      capability: { id: 'text.embedding', revision: 1 },
      instance: { id: 'InfinityLocal', revision: 1 },
      model: 'bge-m3',
    },
    {
      id: 'EmbedCpu',
      revision: 1,
      capability: { id: 'text.embedding', revision: 1 },
      instance: { id: 'OllamaLocal', revision: 1 },
      model: 'bge-m3',
    },
    {
      id: 'Rerank',
      revision: 1,
      capability: { id: 'text.rerank', revision: 1 },
      instance: { id: 'RerankLocal', revision: 1 },
      model: 'rerank',
    },
  ],
  agents: [{ id: 'FileHelper', revision: 1, modelBinding: { id: 'Esmeralda', revision: 2 } }],
  memoryArchives: [{ id: 'ProjectOriginals', revision: 1 }],
  memorySpaces: [{ id: 'ProjectMemory', revision: 1 }],
  workflows: [{ id: 'ConditionalDelivery', revision: 1 }],
  skills: [{ id: 'SessionLoop', revision: 1 }],
};
const recipe = {
  modelBinding: { id: 'Esmeralda', revision: 2 },
  capabilityBindings: { embed: { id: 'Embed', revision: 1 }, embedCpu: { id: 'EmbedCpu', revision: 1 } },
  sourceMemory: {
    bindings: {
      project: {
        archive: { id: 'ProjectOriginals', revision: 1 },
        recall: { plan: { rerank: { id: 'Rerank', revision: 1 } } },
      },
    },
  },
  memory: { bindings: { project: { space: { id: 'ProjectMemory', revision: 1 } } } },
  agents: { bindings: { helper: { id: 'FileHelper', revision: 1 } } },
  workflowBindings: { delivery: { id: 'ConditionalDelivery', revision: 1 } },
  skillBindings: { loop: { id: 'SessionLoop', revision: 1 } },
  permissions: {
    allowedTools: ['Read', 'Write', 'Exec', 'StartJob', 'MemoryRead', 'CronList', 'WebSearch', 'GetCurrentTime'],
  },
};

test('the body is the primary binding at its referenced revision', () => {
  const map = compose(recipe, configs);
  assert.deepEqual(map.body, {
    missing: false,
    switchable: [],
    alternatives: [],
    binding: 'Esmeralda',
    target: { kind: 'model', id: 'Esmeralda' },
    model: 'Esmeralda',
    instance: 'vLLMLocal',
  });
});

test('arms continue to the instances serving their bindings', () => {
  const arms = Object.fromEntries(compose(recipe, configs).arms.map((a) => [a.key, a]));
  assert.equal(arms['capability:embed'].instance, 'InfinityLocal');
  assert.equal(arms['capability:embed'].detail, 'text.embedding');
  assert.deepEqual(arms['capability:embed'].target, { kind: 'capability', id: 'Embed' });
  assert.equal(arms['sourceMemory:project'].instance, 'RerankLocal');
  assert.deepEqual(arms['sourceMemory:project'].target, { kind: 'capability', id: 'Rerank' });
  assert.equal(arms['agent:helper'].instance, 'vLLMLocal');
  assert.equal(arms['workflow:delivery'].instance, undefined);
  assert.equal(arms.tools.label, '8');
  assert.deepEqual(
    arms.tools.tools.map((g) => [g.group, g.names.length]),
    [
      ['files', 2],
      ['execution', 2],
      ['memory', 1],
      ['schedule', 1],
      ['web', 1],
      ['other', 1],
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
  const map = compose({ ...recipe, capabilityBindings: { ocr: { id: 'Ocr', revision: 1 } } }, configs);
  const ocr = map.arms.find((a) => a.key === 'capability:ocr');
  assert.equal(ocr.missing, true);
  assert.equal(ocr.instance, undefined);
  assert.equal(map.body.missing, false);
});

test('calls are counted once per call and target', () => {
  const attempt = (call, kind, id) => ({
    call: { callId: call },
    attempt: { decision: { target: { target: { kind, reference: { id, revision: 1 } } } } },
  });
  const counts = countCalls([
    attempt('a', 'model', 'Esmeralda'),
    attempt('a', 'model', 'Esmeralda'),
    attempt('b', 'model', 'Esmeralda'),
    attempt('c', 'capability', 'Rerank'),
    attempt('d', 'instance', 'vLLMLocal'),
  ]);
  assert.deepEqual(
    [...counts],
    [
      ['model:Esmeralda', 2],
      ['capability:Rerank', 1],
    ],
  );
  assert.equal(armWidth(0), 1.5);
  assert.ok(armWidth(100) > armWidth(10));
  assert.equal(toolGroup('InteractJob'), 'execution');
});

test('the route the recipe names stands apart from the routes a Session may switch to', () => {
  const route = {
    id: 'Brain',
    revision: 2,
    candidates: [
      {
        id: 'Esmeralda',
        target: { kind: 'model', reference: { id: 'Esmeralda', revision: 3 } },
        priority: 0,
        weight: 1,
      },
    ],
  };
  const routed = {
    ...recipe,
    modelRoute: { id: 'Brain', revision: 2 },
    modelSelection: { routes: ['Brain', 'Other'] },
  };
  delete routed.modelBinding;
  const map = compose(routed, { ...configs, routes: [route] });
  assert.equal(map.body.route, 'Brain');
  assert.deepEqual(map.body.switchable, ['Other']);
  assert.deepEqual(map.body.alternatives, [{ route: 'Other', missing: true }]);
  assert.equal(map.body.binding, 'Esmeralda');
});
