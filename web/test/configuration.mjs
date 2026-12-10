import { workflowDiff, workflowEdges } from '../src/features/configuration/workflowGraph.ts';
import test from 'node:test';
import assert from 'node:assert/strict';
import {
  Drafts,
  draftKey,
  Publisher,
  Editors,
  materialize,
  parse,
  put,
  at,
  equal,
} from '../src/features/configuration/editor.ts';
import {
  specialized,
  shape,
  resolve,
  configurationIssues,
  modelRouteChoices,
  issues,
  reference,
} from '../src/features/configuration/schema.ts';
import { configDefinitions } from '../src/configSchemas.ts';
import { Failure } from '../src/protocol.ts';
class Memory {
  values = new Map();
  getItem(k) {
    return this.values.get(k) ?? null;
  }
  setItem(k, v) {
    this.values.set(k, v);
  }
}
test('conditional bounds and exclusive wait presence keep controls while ambiguous shapes fall back', () => {
  assert.equal(shape(configDefinitions.WorkflowNode), 'object');
  const schema = {
    type: 'object',
    properties: { seconds: { type: 'integer', minimum: 1 }, signal: { type: 'string' } },
    oneOf: [{ required: ['seconds'] }, { required: ['signal'] }],
    additionalProperties: false,
  };
  assert.equal(shape(schema), 'object');
  assert.deepEqual(issues(schema, schema, { signal: 'go' }), []);
  assert.deepEqual(issues(schema, schema, {}), [[]]);
  assert.deepEqual(issues(schema, schema, { signal: 'go', seconds: 3 }), [[]]);
  assert.equal(shape({ ...schema, oneOf: [{ required: ['future'] }] }), 'json');
  assert.equal(
    shape({ type: 'object', properties: { name: {} }, allOf: [{ properties: { name: { type: 'number' } } }] }),
    'json',
  );
  assert.equal(shape({ type: 'object', properties: {}, allOf: [{ properties: { future: { maximum: 3 } } }] }), 'json');
});
const prompt = { id: 'draft', revision: 1, content: 'Astronomía 星环', variables: [] };
function setup() {
  const storage = new Memory(),
    store = new Drafts(storage, 'host'),
    key = store.select('prompts', prompt, '0', 'new');
  return { storage, store, key };
}
test('partial numeric and JSON buffers survive host/type/version switching and reload without coercion', () => {
  const { storage, store, key } = setup();
  store.buffer(key, ['revision'], '-', 'integer');
  store.switchKind('instances');
  store.select('prompts', { ...prompt, id: 'second' }, '0', 'other');
  const restored = new Drafts(storage, 'host');
  assert.equal(restored.get(key).buffers['["revision"]'].text, '-');
  assert.throws(() => materialize(restored.get(key)), { code: 'config.input' });
  assert.throws(() => restored.mode(key, 'json'), { code: 'config.input' });
  restored.buffer(key, ['revision'], '2', 'integer');
  restored.set(key, ['future'], { unicode: 'ē' });
  assert.deepEqual(materialize(restored.get(key)).future, { unicode: 'ē' });
  restored.mode(key, 'json');
  restored.mode(key, 'form');
  assert.equal(materialize(restored.get(key)).revision, 2);
  assert.deepEqual(new Drafts(storage, 'other-host').book.drafts, {});
  restored.buffer(key, ['future'], '{"x":', 'json');
  assert.throws(() => materialize(new Drafts(storage, 'host').get(key)), { code: 'config.input' });
});
test('a new configuration replaces an unpublished new draft; unedited drafts are let go', () => {
  const { store, key } = setup();
  store.set(key, ['content'], 'edited');
  const second = store.create('prompts', { ...prompt, id: 'second' });
  assert.equal(second, key);
  assert.equal(materialize(store.get(second)).id, 'second');
  store.select('prompts', { ...prompt, id: 'saved', revision: 2 }, '1', 'saved@1');
  store.select('prompts', { ...prompt, id: 'other', revision: 2 }, '1', 'other');
  assert.equal(store.book.drafts[draftKey('prompts', 'saved@1')], undefined);
  assert.equal(store.book.drafts[key], undefined);
  const edited = store.select('prompts', { ...prompt, id: 'kept', revision: 2 }, '1', 'kept@1');
  store.set(edited, ['content'], 'changed');
  store.select('prompts', { ...prompt, id: 'later', revision: 2 }, '1', 'later@1');
  assert.equal(materialize(store.get(edited)).content, 'changed');
});
test('array removals reindex only affected buffers; prototype names remain ordinary data', () => {
  const { store, key } = setup();
  store.set(key, ['numbers'], [1, 2, 3]);
  store.buffer(key, ['numbers', 2], '7', 'integer');
  store.remove(key, ['numbers', 0]);
  assert.deepEqual(materialize(store.get(key)).numbers, [2, 7]);
  store.append(key, ['numbers'], 8);
  assert.deepEqual(materialize(store.get(key)).numbers, [2, 7, 8]);
  const value = put(parse('{"__proto__":{"safe":true}}'), ['__proto__', 'test'], 'value');
  assert.equal(at(value, ['__proto__', 'test']), 'value');
  assert.equal({}.test, undefined);
  assert.equal(at({}, ['constructor']), undefined);
  for (const text of ['9007199254740993', '1e999', '{"x":9007199254740993}'])
    assert.throws(() => parse(text), { code: 'config.input' });
});
test('dynamic parameters use selected definition/driver; unknown or compound schemas fall back without losing values', () => {
  const catalog = {
    configs: {
      instances: [{ id: 'i', revision: 1, driver: 'future' }],
      capabilities: [
        {
          id: 'cap',
          revision: 1,
          parametersSchema: {
            type: 'object',
            properties: { count: { type: 'integer', minimum: 1, maximum: 4 } },
            additionalProperties: false,
          },
        },
      ],
    },
    drivers: [{ id: 'future', modelParametersSchema: { type: 'object', properties: { custom: { type: 'boolean' } } } }],
  };
  const body = {
    id: 'b',
    revision: 1,
    capability: { id: 'cap', revision: 1 },
    instance: { id: 'i', revision: 1 },
    model: 'custom',
    parameters: { count: 7 },
    timeoutSeconds: 20,
    maxOutputBytes: 1024,
  };
  assert.deepEqual(configurationIssues('capabilityBindings', body, catalog), [['parameters', 'count']]);
  assert.equal(
    shape(specialized('bindings', body, catalog, ['parameters'], { schema: {}, root: {} }).schema),
    'object',
  );
  const root = { $defs: { n: { type: 'integer' } } };
  assert.equal(shape(resolve({ $ref: '#/$defs/n' }, root)), 'integer');
  assert.equal(shape({ oneOf: [{ type: 'string' }, { type: 'number' }] }), 'json');
  assert.equal(shape(resolve({ $ref: 'https://unused.invalid/schema' }, {})), 'json');
  assert.equal(shape(resolve({ $ref: '#/$defs/n' }, { $defs: { n: { $ref: '#/$defs/n' } } })), 'json');
});
test('storage failure or corruption prevents publication before network dispatch', async () => {
  const { storage, store, key } = setup();
  let calls = 0;
  storage.setItem = () => {
    throw Error('quota');
  };
  const pub = new Publisher(store, async () => {
    calls++;
    return prompt;
  });
  await assert.rejects(pub.publish(key), { code: 'config.storage' });
  assert.equal(calls, 0);
  assert.equal(store.get(key).pending, undefined);
  storage.setItem = Memory.prototype.setItem;
  store.change(key, { pending: { body: { ...prompt, revision: 4 }, expected: '0' } });
  assert.throws(() => new Drafts(storage, 'host'), { code: 'config.storage' });
  storage.setItem(store.key, 'bad');
  assert.throws(() => new Drafts(storage, 'host'), { code: 'config.storage' });
});
test('accepted request with missing response confirms exact revision once; mismatched revisions preserve draft', async () => {
  const { store, key } = setup();
  let posts = 0;
  const pub = new Publisher(store, async ({ method }) => {
    if (method === 'POST') {
      posts++;
      throw new Failure('connection.failed', 'lost');
    }
    return { ...prompt, variables: [] };
  });
  assert.equal(await pub.publish(key), 'published');
  assert.equal(posts, 1);
  assert.equal(store.get(key).expected, '1');
  assert.equal(materialize(store.get(key)).revision, 2);
  const conflict = new Publisher(store, async ({ method }) => {
    if (method === 'POST') throw new Failure('config.revisionConflict', 'conflict', true);
    return { ...prompt, revision: 2, content: 'Someone else' };
  });
  await assert.rejects(conflict.publish(key), { code: 'config.revisionConflict' });
  assert.equal(materialize(store.get(key)).content, prompt.content);
  assert.equal(store.get(key).expected, '1');
  assert.equal(store.get(key).pending, undefined);
});
test('unknown publication survives reload; explicit retry uses original immutable body and retains later edits', async () => {
  const { storage, store, key } = setup();
  let posts = [];
  let pub = new Publisher(store, async ({ method }, body) => {
    if (method === 'POST') posts.push(structuredClone(body));
    throw new Failure('connection.failed', 'offline');
  });
  await assert.rejects(pub.publish(key), { code: 'config.uncertain' });
  assert.throws(() => store.discard(key), { code: 'config.uncertain' });
  const restored = new Drafts(storage, 'host');
  restored.set(key, ['content'], 'later edit');
  pub = new Publisher(restored, async ({ method }, body) => {
    if (method === 'POST') {
      posts.push(structuredClone(body));
      return body;
    }
    throw new Failure('config.missing', 'missing', true);
  });
  await assert.rejects(pub.publish(key), { code: 'config.uncertain' });
  assert.equal(posts.length, 1);
  await pub.publish(key, true);
  assert.deepEqual(posts[0], posts[1]);
  assert.equal(materialize(restored.get(key)).content, 'later edit');
  assert.equal(restored.get(key).expected, '0');
});
test('one App owns in-flight lock across navigation; late responses preserve other drafts and host isolation', async () => {
  const storage = new Memory(),
    editors = new Editors();
  let resolve,
    calls = 0;
  const request = async (_target, body) => {
    calls++;
    return await new Promise((r) => (resolve = () => r(body)));
  };
  const first = editors.get(storage, 'host', request);
  const key = first.store.select('prompts', prompt, '0', 'new');
  const pending = first.publisher.publish(key);
  const returned = editors.get(storage, 'host', request);
  assert.equal(first, returned);
  assert(returned.publisher.busy);
  await assert.rejects(returned.publisher.publish(key), { code: 'config.busy' });
  const other = returned.store.select('prompts', { ...prompt, id: 'second', content: 'different' }, '0', 'other');
  returned.store.set(other, ['content'], 'typed while navigating');
  resolve();
  await pending;
  assert.equal(calls, 1);
  assert.equal(returned.store.book.active.prompts, other);
  assert.equal(materialize(returned.store.get(other)).content, 'typed while navigating');
  assert(!returned.publisher.busy);
  assert.notEqual(editors.get(storage, 'other', request), first);
  assert(equal({ a: [1], b: 2 }, { b: 2, a: [1] }));
});
test('workflow kind selects registered config schemas and preserves unknown draft values', () => {
  const { store, key } = setup();
  const body = {
    id: 'batch',
    revision: 1,
    inputSchema: {},
    outputSchema: {},
    nodes: [
      {
        id: 'items',
        kind: 'foreach',
        config: { workflow: 'child', maxItems: 17 },
        input: { $input: '' },
        dependsOn: [],
        maxAttempts: 2,
        timeoutSeconds: 20,
      },
    ],
    output: { $step: 'items', pointer: '' },
    maxConcurrent: 1,
    timeoutSeconds: 30,
  };
  const schema = {
    type: 'object',
    properties: { workflow: { type: 'string', minLength: 1 }, maxItems: { type: 'integer', minimum: 1, maximum: 16 } },
    required: ['workflow', 'maxItems'],
    additionalProperties: false,
  };
  const catalog = { configs: {}, drivers: [], nodes: [{ kind: 'foreach', configSchema: schema }] };
  assert.deepEqual(configurationIssues('workflows', body, catalog), [['nodes', 0, 'config', 'maxItems']]);
  body.nodes[0].config.maxItems = 2;
  assert.deepEqual(configurationIssues('workflows', body, catalog), []);
  assert.deepEqual(
    specialized('workflows', body, catalog, ['nodes', 0, 'config'], { schema: {}, root: {} }).schema,
    schema,
  );
  // Input remains a mapping template rather than a resolved executor input.
  assert.deepEqual(specialized('workflows', body, catalog, ['nodes', 0, 'input'], { schema: {}, root: {} }).schema, {});
  const workflowKey = store.select('workflows', body, '0', 'new');
  store.set(workflowKey, ['nodes', 0, 'kind'], 'future');
  const unknown = materialize(store.get(workflowKey));
  assert.deepEqual(unknown.nodes[0].config, { workflow: 'child', maxItems: 2 });
  assert.deepEqual(configurationIssues('workflows', unknown, catalog), []);
  assert.deepEqual(configurationIssues('workflows', unknown, { configs: {}, drivers: [] }), []);
  assert(store.get(key));
});

test('self-contained loop manifests expose fields and enforce the iteration bound', () => {
  const schema = {
    $defs: { WorkflowLoopConfig: configDefinitions.WorkflowLoopConfig },
    $ref: '#/$defs/WorkflowLoopConfig',
  };
  const body = { nodes: [{ kind: 'loop', config: { workflow: 'body', maxIterations: 17, stateSchema: {} } }] };
  const catalog = { configs: {}, drivers: [], nodes: [{ kind: 'loop', configSchema: schema }] };
  const selected = specialized('workflows', body, catalog, ['nodes', 0, 'config'], { schema: {}, root: {} });
  assert.equal(shape(resolve(selected.schema, selected.root)), 'object');
  assert.deepEqual(issues(selected.schema, selected.root, body.nodes[0].config), [['maxIterations']]);
  body.nodes[0].config.maxIterations = 3;
  assert.deepEqual(issues(selected.schema, selected.root, body.nodes[0].config), []);
  assert.equal(shape(resolve({ ...schema, type: 'array' }, schema)), 'json');
});

test('skills use typed external configuration and immutable recipe references', () => {
  const body = {
    id: 'review',
    revision: 1,
    description: 'Review changes',
    content: 'Review $ARGUMENTS',
    argumentNames: ['file'],
    disableModelInvocation: false,
  };
  assert.deepEqual(configurationIssues('skills', body, { configs: {}, drivers: [] }), []);
  const storage = new Memory(),
    store = new Drafts(storage, 'host');
  const key = store.select('skills', body, '0', 'new');
  store.set(key, ['content'], 'Changed $ARGUMENTS');
  assert.equal(materialize(new Drafts(storage, 'host').get(key)).content, 'Changed $ARGUMENTS');
  assert.equal(reference('recipes', ['skillBindings', 'review']), 'skills');
});

test('a restored canvas keeps coordinates and opaque node configuration outside its execution diff', () => {
  const storage = new Memory();
  const store = new Drafts(storage, 'one');
  const doc = {
    id: 'Example',
    revision: 2,
    nodes: [{ id: 'writer', kind: 'extension', config: { future: { value: 5 } } }],
  };
  const key = store.select('workflows', doc, '1', 'Example@1');
  store.mode(key, 'canvas');
  store.change(key, { layout: { writer: { x: 48, y: 29 } } });
  const restored = new Drafts(storage, 'one').get(key);
  assert.deepEqual(restored.layout, { writer: { x: 48, y: 29 } });
  assert.deepEqual(materialize(restored), doc);
  assert.equal(restored.baseId, 'Example');
  assert.deepEqual(workflowDiff({ ...doc, revision: 1 }, materialize(restored)), []);
  assert.deepEqual(new Drafts(storage, 'two').book.drafts, {});
});

test('canvas edges preserve mapping location, condition and order, leaving literal references opaque', () => {
  const nodes = [
    {
      id: 'finish',
      dependsOn: ['start'],
      input: { a: [{ $step: 'data', pointer: '/x' }], b: { $literal: { $step: 'ignored', pointer: '' } } },
      when: { $step: 'condition', pointer: '' },
    },
  ];
  assert.deepEqual(workflowEdges(nodes), [
    { from: 'start', to: 'finish', field: 'dependsOn', path: [0] },
    { from: 'data', to: 'finish', field: 'input', path: ['a', 0] },
    { from: 'condition', to: 'finish', field: 'when', path: [] },
  ]);
});
test('workflow review identifies a node edit independently of changed scheduling order', () => {
  const a = { id: 'a', config: { value: 1 } },
    b = { id: 'b', config: {} },
    changed = { ...a, config: { value: 2 } };
  assert.deepEqual(workflowDiff({ nodes: [a, b] }, { nodes: [b, changed] }), [
    { node: 'a', field: 'config', before: { value: 1 }, after: { value: 2 } },
    { field: 'nodes', before: ['a', 'b'], after: ['b', 'a'] },
  ]);
});

test('a workflow draft cannot replace another workflow that happens to have the same revision', async () => {
  const draft = {
    id: 'Selected',
    revision: 2,
    inputSchema: {},
    outputSchema: {},
    maxConcurrent: 1,
    timeoutSeconds: 30,
    nodes: [{ id: 'copy', kind: 'value', config: {}, input: {}, dependsOn: [], maxAttempts: 1, timeoutSeconds: 5 }],
    output: null,
  };
  const store = new Drafts(new Memory(), 'host');
  const key = store.select('workflows', draft, '1', 'Selected@1');
  store.set(key, ['id'], 'Other');
  const publisher = new Publisher(store, async () => {
    assert.fail('A renamed draft reached publication');
  });
  await assert.rejects(publisher.publish(key), { code: 'config.input' });
  assert.equal(store.get(key).pending, undefined);
});
test('a conflicted draft rebases onto the latest revision with its edits and unfinished input', async () => {
  const { store } = setup();
  const key = store.select('prompts', { ...prompt, revision: 2 }, '1', 'draft@1');
  store.set(key, ['content'], 'Edited');
  const conflict = new Publisher(store, async ({ method }) => {
    if (method === 'POST') throw new Failure('config.revisionConflict', 'conflict', true);
    return { ...prompt, revision: 2, content: 'Someone else' };
  });
  await assert.rejects(conflict.publish(key), { code: 'config.revisionConflict' });
  store.buffer(key, ['variables'], '[', 'json');
  const moved = store.rebase(key, { ...prompt, revision: 3 });
  assert.equal(store.book.active.prompts, moved);
  assert.equal(store.book.drafts[key], undefined);
  assert.equal(store.get(moved).expected, '3');
  assert.equal(parse(store.get(moved).text).revision, 4);
  assert.equal(parse(store.get(moved).text).content, 'Edited');
  assert.equal(Object.values(store.get(moved).buffers)[0].text, '[');
  assert.throws(() => store.rebase(moved, { ...prompt, id: 'other', revision: 5 }), { code: 'config.input' });
});

test('recipe choices come from the newest enabled chat routes with enrolled model candidates', () => {
  const route = {
    id: 'pool',
    revision: 1,
    enabled: true,
    requirements: { capabilities: ['chat'] },
    candidates: [{ target: { kind: 'model' } }],
  };
  assert.deepEqual(
    modelRouteChoices([
      { id: 'enrolled', revision: 1, providerModel: 'upstream' },
      { ...route, id: 'retired', revision: 2, enabled: false },
      { ...route, id: 'retired' },
      { ...route, id: 'empty', candidates: [] },
      { ...route, id: 'image', requirements: { capabilities: ['image'] } },
      { ...route, id: 'mixed', candidates: [...route.candidates, { target: { kind: 'capability' } }] },
      route,
    ]),
    [route],
  );
});

test('a family branch may inherit its route but cannot replace it with a direct binding', () => {
  const catalog = { configs: {}, drivers: [] };
  const root = { modelRoute: { id: 'Chat', revision: 1 } };
  const errors = configurationIssues(
    'recipeFamilies',
    {
      id: 'Family',
      revision: 1,
      root,
      branches: {
        Inherits: {},
        Legacy: { modelRoute: null, modelBinding: { id: 'enrolled', revision: 1 } },
      },
    },
    catalog,
  );
  assert(errors.some((path) => equal(path, ['branches', 'Legacy', 'modelRoute'])));
  assert(!errors.some((path) => equal(path, ['branches', 'Inherits', 'modelRoute'])));
});

test('language drafts rebase independent edits and recognize normalized publication receipts', async () => {
  const { store } = setup();
  const doc = { id: 'guide', revision: 2, variables: [], variants: { 'zh-cn': '查条件', en: 'Inspect effects' } };
  const key = store.select('prompts', doc, '1', 'guide@1');
  store.set(key, ['variants', 'en'], 'Cite affected callers.');
  const next = store.rebase(key, { ...doc, variants: { 'zh-cn': '列出条件', en: 'Inspect effects', la: 'Lege.' } });
  const body = materialize(store.get(next));
  assert.deepEqual(body.variants, { 'zh-cn': '列出条件', en: 'Cite affected callers.', la: 'Lege.' });
  assert.deepEqual(configurationIssues('prompts', body, { configs: {}, promptLanguageVariants: false }), [
    ['variants'],
  ]);
  const publisher = new Publisher(store, async () => ({
    ...body,
    variants: { 'zh-CN': '列出条件', en: 'Cite affected callers.', la: 'Lege.' },
  }));
  assert.equal(await publisher.publish(next), 'published');
});
