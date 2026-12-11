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
    properties: { Seconds: { type: 'integer', minimum: 1 }, Signal: { type: 'string' } },
    oneOf: [{ required: ['Seconds'] }, { required: ['Signal'] }],
    additionalProperties: false,
  };
  assert.equal(shape(schema), 'object');
  assert.deepEqual(issues(schema, schema, { Signal: 'go' }), []);
  assert.deepEqual(issues(schema, schema, {}), [[]]);
  assert.deepEqual(issues(schema, schema, { Signal: 'go', Seconds: 3 }), [[]]);
  assert.equal(shape({ ...schema, oneOf: [{ required: ['future'] }] }), 'json');
  assert.equal(
    shape({ type: 'object', properties: { Name: {} }, allOf: [{ properties: { Name: { type: 'number' } } }] }),
    'json',
  );
  assert.equal(shape({ type: 'object', properties: {}, allOf: [{ properties: { future: { maximum: 3 } } }] }), 'json');
});
const prompt = { Id: 'draft', Revision: 1, Content: 'Astronomía 星环', Variables: [] };
function setup() {
  const storage = new Memory(),
    store = new Drafts(storage, 'host'),
    key = store.select('Prompts', prompt, '0', 'new');
  return { storage, store, key };
}
test('partial numeric and JSON buffers survive host/type/version switching and reload without coercion', () => {
  const { storage, store, key } = setup();
  store.buffer(key, ['Revision'], '-', 'integer');
  store.switchKind('Instances');
  store.select('Prompts', { ...prompt, Id: 'second' }, '0', 'other');
  const restored = new Drafts(storage, 'host');
  assert.equal(restored.get(key).buffers['["Revision"]'].text, '-');
  assert.throws(() => materialize(restored.get(key)), { code: 'Config.Input' });
  assert.throws(() => restored.mode(key, 'json'), { code: 'Config.Input' });
  restored.buffer(key, ['Revision'], '2', 'integer');
  restored.set(key, ['future'], { unicode: 'ē' });
  assert.deepEqual(materialize(restored.get(key)).future, { unicode: 'ē' });
  restored.mode(key, 'json');
  restored.mode(key, 'form');
  assert.equal(materialize(restored.get(key)).Revision, 2);
  assert.deepEqual(new Drafts(storage, 'other-host').book.drafts, {});
  restored.buffer(key, ['future'], '{"x":', 'json');
  assert.throws(() => materialize(new Drafts(storage, 'host').get(key)), { code: 'Config.Input' });
});
test('a new configuration replaces an unpublished new draft; unedited drafts are let go', () => {
  const { store, key } = setup();
  store.set(key, ['Content'], 'edited');
  const second = store.create('Prompts', { ...prompt, Id: 'second' });
  assert.equal(second, key);
  assert.equal(materialize(store.get(second)).Id, 'second');
  store.select('Prompts', { ...prompt, Id: 'saved', Revision: 2 }, '1', 'saved@1');
  store.select('Prompts', { ...prompt, Id: 'other', Revision: 2 }, '1', 'other');
  assert.equal(store.book.drafts[draftKey('Prompts', 'saved@1')], undefined);
  assert.equal(store.book.drafts[key], undefined);
  const edited = store.select('Prompts', { ...prompt, Id: 'kept', Revision: 2 }, '1', 'kept@1');
  store.set(edited, ['Content'], 'changed');
  store.select('Prompts', { ...prompt, Id: 'later', Revision: 2 }, '1', 'later@1');
  assert.equal(materialize(store.get(edited)).Content, 'changed');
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
    assert.throws(() => parse(text), { code: 'Config.Input' });
});
test('dynamic parameters use selected definition/driver; unknown or compound schemas fall back without losing values', () => {
  const catalog = {
    configs: {
      Instances: [{ Id: 'i', Revision: 1, Driver: 'future' }],
      Capabilities: [
        {
          Id: 'cap',
          Revision: 1,
          ParametersSchema: {
            type: 'object',
            properties: { Count: { type: 'integer', minimum: 1, maximum: 4 } },
            additionalProperties: false,
          },
        },
      ],
    },
    drivers: [{ Id: 'future', ModelParametersSchema: { type: 'object', properties: { custom: { type: 'boolean' } } } }],
  };
  const body = {
    Id: 'b',
    Revision: 1,
    Capability: { Id: 'cap' },
    Instance: { Id: 'i' },
    Model: 'custom',
    Parameters: { Count: 7 },
    TimeoutSeconds: 20,
    MaxOutputBytes: 1024,
  };
  assert.deepEqual(configurationIssues('CapabilityBindings', body, catalog), [['Parameters', 'Count']]);
  assert.equal(
    shape(specialized('Bindings', body, catalog, ['Parameters'], { schema: {}, root: {} }).schema),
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
  await assert.rejects(pub.publish(key), { code: 'Config.Storage' });
  assert.equal(calls, 0);
  assert.equal(store.get(key).pending, undefined);
  storage.setItem = Memory.prototype.setItem;
  store.change(key, { pending: { body: { ...prompt, Revision: 4 }, expected: '0' } });
  assert.throws(() => new Drafts(storage, 'host'), { code: 'Config.Storage' });
  storage.setItem(store.key, 'bad');
  assert.throws(() => new Drafts(storage, 'host'), { code: 'Config.Storage' });
});
test('accepted request with missing response confirms exact revision once; mismatched revisions preserve draft', async () => {
  const { store, key } = setup();
  let posts = 0;
  const pub = new Publisher(store, async ({ method }) => {
    if (method === 'POST') {
      posts++;
      throw new Failure('Connection.Failed', 'lost');
    }
    return { ...prompt, Variables: [] };
  });
  assert.equal(await pub.publish(key), 'Published');
  assert.equal(posts, 1);
  assert.equal(store.get(key).expected, '1');
  assert.equal(materialize(store.get(key)).Revision, 2);
  const conflict = new Publisher(store, async ({ method }) => {
    if (method === 'POST') throw new Failure('Config.RevisionConflict', 'conflict', true);
    return { ...prompt, Revision: 2, Content: 'Someone else' };
  });
  await assert.rejects(conflict.publish(key), { code: 'Config.RevisionConflict' });
  assert.equal(materialize(store.get(key)).Content, prompt.Content);
  assert.equal(store.get(key).expected, '1');
  assert.equal(store.get(key).pending, undefined);
});
test('unknown publication survives reload; explicit retry uses original immutable body and retains later edits', async () => {
  const { storage, store, key } = setup();
  let posts = [];
  let pub = new Publisher(store, async ({ method }, body) => {
    if (method === 'POST') posts.push(structuredClone(body));
    throw new Failure('Connection.Failed', 'offline');
  });
  await assert.rejects(pub.publish(key), { code: 'Config.Uncertain' });
  assert.throws(() => store.discard(key), { code: 'Config.Uncertain' });
  const restored = new Drafts(storage, 'host');
  restored.set(key, ['Content'], 'later edit');
  pub = new Publisher(restored, async ({ method }, body) => {
    if (method === 'POST') {
      posts.push(structuredClone(body));
      return body;
    }
    throw new Failure('Config.Missing', 'missing', true);
  });
  await assert.rejects(pub.publish(key), { code: 'Config.Uncertain' });
  assert.equal(posts.length, 1);
  await pub.publish(key, true);
  assert.deepEqual(posts[0], posts[1]);
  assert.equal(materialize(restored.get(key)).Content, 'later edit');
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
  const key = first.store.select('Prompts', prompt, '0', 'new');
  const pending = first.publisher.publish(key);
  const returned = editors.get(storage, 'host', request);
  assert.equal(first, returned);
  assert(returned.publisher.busy);
  await assert.rejects(returned.publisher.publish(key), { code: 'Config.Busy' });
  const other = returned.store.select('Prompts', { ...prompt, Id: 'second', Content: 'different' }, '0', 'other');
  returned.store.set(other, ['Content'], 'typed while navigating');
  resolve();
  await pending;
  assert.equal(calls, 1);
  assert.equal(returned.store.book.active.Prompts, other);
  assert.equal(materialize(returned.store.get(other)).Content, 'typed while navigating');
  assert(!returned.publisher.busy);
  assert.notEqual(editors.get(storage, 'other', request), first);
  assert(equal({ a: [1], b: 2 }, { b: 2, a: [1] }));
});
test('workflow kind selects registered config schemas and preserves unknown draft values', () => {
  const { store, key } = setup();
  const body = {
    Id: 'batch',
    Revision: 1,
    InputSchema: {},
    OutputSchema: {},
    Nodes: [
      {
        Id: 'items',
        Kind: 'Foreach',
        Config: { Workflow: 'child', MaxItems: 17 },
        Input: { $Input: '' },
        DependsOn: [],
        MaxAttempts: 2,
        TimeoutSeconds: 20,
      },
    ],
    Output: { $Step: 'items', Pointer: '' },
    MaxConcurrent: 1,
    TimeoutSeconds: 30,
  };
  const schema = {
    type: 'object',
    properties: { Workflow: { type: 'string', minLength: 1 }, MaxItems: { type: 'integer', minimum: 1, maximum: 16 } },
    required: ['Workflow', 'MaxItems'],
    additionalProperties: false,
  };
  const catalog = { configs: {}, drivers: [], nodes: [{ Kind: 'Foreach', ConfigSchema: schema }] };
  assert.deepEqual(configurationIssues('Workflows', body, catalog), [['Nodes', 0, 'Config', 'MaxItems']]);
  body.Nodes[0].Config.MaxItems = 2;
  assert.deepEqual(configurationIssues('Workflows', body, catalog), []);
  assert.deepEqual(
    specialized('Workflows', body, catalog, ['Nodes', 0, 'Config'], { schema: {}, root: {} }).schema,
    schema,
  );
  // Input remains a mapping template rather than a resolved executor input.
  assert.deepEqual(specialized('Workflows', body, catalog, ['Nodes', 0, 'Input'], { schema: {}, root: {} }).schema, {});
  const workflowKey = store.select('Workflows', body, '0', 'new');
  store.set(workflowKey, ['Nodes', 0, 'Kind'], 'future');
  const unknown = materialize(store.get(workflowKey));
  assert.deepEqual(unknown.Nodes[0].Config, { Workflow: 'child', MaxItems: 2 });
  assert.deepEqual(configurationIssues('Workflows', unknown, catalog), []);
  assert.deepEqual(configurationIssues('Workflows', unknown, { configs: {}, drivers: [] }), []);
  assert(store.get(key));
});

test('self-contained loop manifests expose fields and enforce the iteration bound', () => {
  const schema = {
    $defs: { WorkflowLoopConfig: configDefinitions.WorkflowLoopConfig },
    $ref: '#/$defs/WorkflowLoopConfig',
  };
  const body = { Nodes: [{ Kind: 'Loop', Config: { Workflow: 'body', MaxIterations: 17, StateSchema: {} } }] };
  const catalog = { configs: {}, drivers: [], nodes: [{ Kind: 'Loop', ConfigSchema: schema }] };
  const selected = specialized('Workflows', body, catalog, ['Nodes', 0, 'Config'], { schema: {}, root: {} });
  assert.equal(shape(resolve(selected.schema, selected.root)), 'object');
  assert.deepEqual(issues(selected.schema, selected.root, body.Nodes[0].Config), [['MaxIterations']]);
  body.Nodes[0].Config.MaxIterations = 3;
  assert.deepEqual(issues(selected.schema, selected.root, body.Nodes[0].Config), []);
  assert.equal(shape(resolve({ ...schema, type: 'array' }, schema)), 'json');
});

test('skills use typed external configuration and immutable recipe references', () => {
  const body = {
    Id: 'review',
    Revision: 1,
    Description: 'Review changes',
    Content: 'Review $ARGUMENTS',
    ArgumentNames: ['File'],
    DisableModelInvocation: false,
  };
  assert.deepEqual(configurationIssues('Skills', body, { configs: {}, drivers: [] }), []);
  const storage = new Memory(),
    store = new Drafts(storage, 'host');
  const key = store.select('Skills', body, '0', 'new');
  store.set(key, ['Content'], 'Changed $ARGUMENTS');
  assert.equal(materialize(new Drafts(storage, 'host').get(key)).Content, 'Changed $ARGUMENTS');
  assert.equal(reference('Recipes', ['SkillBindings', 'review']), 'Skills');
});

test('a restored canvas keeps coordinates and opaque node configuration outside its execution diff', () => {
  const storage = new Memory();
  const store = new Drafts(storage, 'one');
  const doc = {
    Id: 'Example',
    Revision: 2,
    Nodes: [{ Id: 'writer', Kind: 'extension', Config: { future: { Value: 5 } } }],
  };
  const key = store.select('Workflows', doc, '1', 'Example@1');
  store.mode(key, 'canvas');
  store.change(key, { layout: { writer: { x: 48, y: 29 } } });
  const restored = new Drafts(storage, 'one').get(key);
  assert.deepEqual(restored.layout, { writer: { x: 48, y: 29 } });
  assert.deepEqual(materialize(restored), doc);
  assert.equal(restored.baseId, 'Example');
  assert.deepEqual(workflowDiff({ ...doc, Revision: 1 }, materialize(restored)), []);
  assert.deepEqual(new Drafts(storage, 'two').book.drafts, {});
});

test('canvas edges preserve mapping location, condition and order, leaving literal references opaque', () => {
  const nodes = [
    {
      Id: 'finish',
      DependsOn: ['start'],
      Input: { a: [{ $Step: 'data', Pointer: '/x' }], b: { $Literal: { $Step: 'ignored', Pointer: '' } } },
      When: { $Step: 'condition', Pointer: '' },
    },
  ];
  assert.deepEqual(workflowEdges(nodes), [
    { from: 'start', to: 'finish', field: 'DependsOn', path: [0] },
    { from: 'data', to: 'finish', field: 'Input', path: ['a', 0] },
    { from: 'condition', to: 'finish', field: 'When', path: [] },
  ]);
});
test('workflow review identifies a node edit independently of changed scheduling order', () => {
  const a = { Id: 'a', Config: { Value: 1 } },
    b = { Id: 'b', Config: {} },
    changed = { ...a, Config: { Value: 2 } };
  assert.deepEqual(workflowDiff({ Nodes: [a, b] }, { Nodes: [b, changed] }), [
    { node: 'a', field: 'Config', before: { Value: 1 }, after: { Value: 2 } },
    { field: 'Nodes', before: ['a', 'b'], after: ['b', 'a'] },
  ]);
});

test('a workflow draft cannot replace another workflow that happens to have the same revision', async () => {
  const draft = {
    Id: 'Selected',
    Revision: 2,
    InputSchema: {},
    OutputSchema: {},
    MaxConcurrent: 1,
    TimeoutSeconds: 30,
    Nodes: [{ Id: 'copy', Kind: 'Value', Config: {}, Input: {}, DependsOn: [], MaxAttempts: 1, TimeoutSeconds: 5 }],
    Output: null,
  };
  const store = new Drafts(new Memory(), 'host');
  const key = store.select('Workflows', draft, '1', 'Selected@1');
  store.set(key, ['Id'], 'Other');
  const publisher = new Publisher(store, async () => {
    assert.fail('A renamed draft reached publication');
  });
  await assert.rejects(publisher.publish(key), { code: 'Config.Input' });
  assert.equal(store.get(key).pending, undefined);
});
test('a conflicted draft rebases onto the latest revision with its edits and unfinished input', async () => {
  const { store } = setup();
  const key = store.select('Prompts', { ...prompt, Revision: 2 }, '1', 'draft@1');
  store.set(key, ['Content'], 'Edited');
  const conflict = new Publisher(store, async ({ method }) => {
    if (method === 'POST') throw new Failure('Config.RevisionConflict', 'conflict', true);
    return { ...prompt, Revision: 2, Content: 'Someone else' };
  });
  await assert.rejects(conflict.publish(key), { code: 'Config.RevisionConflict' });
  store.buffer(key, ['Variables'], '[', 'json');
  const moved = store.rebase(key, { ...prompt, Revision: 3 });
  assert.equal(store.book.active.Prompts, moved);
  assert.equal(store.book.drafts[key], undefined);
  assert.equal(store.get(moved).expected, '3');
  assert.equal(parse(store.get(moved).text).Revision, 4);
  assert.equal(parse(store.get(moved).text).Content, 'Edited');
  assert.equal(Object.values(store.get(moved).buffers)[0].text, '[');
  assert.throws(() => store.rebase(moved, { ...prompt, Id: 'other', Revision: 5 }), { code: 'Config.Input' });
});

test('recipe choices come from the newest enabled chat routes with enrolled model candidates', () => {
  const route = {
    Id: 'pool',
    Revision: 1,
    Enabled: true,
    Requirements: { Capabilities: ['Chat'] },
    Candidates: [{ Target: { Kind: 'Model' } }],
  };
  assert.deepEqual(
    modelRouteChoices([
      { Id: 'enrolled', Revision: 1, ProviderModel: 'upstream' },
      { ...route, Id: 'retired', Revision: 2, Enabled: false },
      { ...route, Id: 'retired' },
      { ...route, Id: 'empty', Candidates: [] },
      { ...route, Id: 'image', Requirements: { Capabilities: ['image'] } },
      { ...route, Id: 'mixed', Candidates: [...route.Candidates, { Target: { Kind: 'Capability' } }] },
      route,
    ]),
    [route],
  );
});

test('a family branch may inherit its route but cannot replace it with a direct binding', () => {
  const catalog = { configs: {}, drivers: [] };
  const root = { ModelRoute: { Id: 'Chat' } };
  const errors = configurationIssues(
    'RecipeFamilies',
    {
      Id: 'Family',
      Revision: 1,
      Root: root,
      Branches: {
        Inherits: {},
        Legacy: { ModelRoute: null, ModelBinding: { Id: 'enrolled' } },
      },
    },
    catalog,
  );
  assert(errors.some((path) => equal(path, ['Branches', 'Legacy', 'ModelRoute'])));
  assert(!errors.some((path) => equal(path, ['Branches', 'Inherits', 'ModelRoute'])));
});

test('language drafts rebase independent edits and recognize normalized publication receipts', async () => {
  const { store } = setup();
  const doc = { Id: 'guide', Revision: 2, Variables: [], Variants: { 'zh-cn': '查条件', en: 'Inspect effects' } };
  const key = store.select('Prompts', doc, '1', 'guide@1');
  store.set(key, ['Variants', 'en'], 'Cite affected callers.');
  const next = store.rebase(key, { ...doc, Variants: { 'zh-cn': '列出条件', en: 'Inspect effects', la: 'Lege.' } });
  const body = materialize(store.get(next));
  assert.deepEqual(body.Variants, { 'zh-cn': '列出条件', en: 'Cite affected callers.', la: 'Lege.' });
  assert.deepEqual(configurationIssues('Prompts', body, { configs: {}, promptLanguageVariants: false }), [
    ['Variants'],
  ]);
  const publisher = new Publisher(store, async () => ({
    ...body,
    Variants: { 'zh-CN': '列出条件', en: 'Cite affected callers.', la: 'Lege.' },
  }));
  assert.equal(await publisher.publish(next), 'Published');
});
