import test from 'node:test';
import assert from 'node:assert/strict';
import {
  bindingFor,
  replacementName,
  rosterTags,
  suggestedTags,
  toggledTags,
} from '../src/features/configuration/roster.ts';

const manifest = (id, capabilities, models = false) => ({
  Id: id,
  Version: '1',
  Protocol: id,
  Capabilities: capabilities,
  RemoteCancellation: false,
  ...(models ? { ModelRecipes: { Version: '1', Profiles: ['Agent'] } } : {}),
});
// The catalog lists one vLLM driver with every capability it serves.
const vllm = manifest('vLLM', ['Chat', 'Tools', 'Reasoning', 'Vision.Describe', 'Vision.Ocr', 'Text.Embedding'], true);
const roster = {
  driver: vllm,
  bound: [],
  names: new Set(),
  definitions: [
    { Id: 'Vision.Ocr', Revision: 2 },
    { Id: 'Vision.Describe', Revision: 1 },
    { Id: 'Text.Embedding', Revision: 1 },
  ],
};
const instance = { Id: 'vLLM@Local', Revision: 3 };

test('a chat server offers every capability of its driver', () => {
  assert.deepEqual(rosterTags(roster), vllm.Capabilities);
  assert.deepEqual(suggestedTags(roster, 'Qwen3-32B'), ['Chat', 'Tools', 'Reasoning']);
  assert.deepEqual(suggestedTags(roster, 'MiniCPM-V-4.5-OCR'), ['Vision.Ocr']);
});

test('a capability tag replaces the model tags and a model tag replaces the capability', () => {
  assert.deepEqual(toggledTags(roster, ['Chat', 'Tools'], 'Vision.Describe'), ['Vision.Describe']);
  assert.deepEqual(toggledTags(roster, ['Vision.Describe'], 'Chat'), ['Chat']);
  assert.deepEqual(toggledTags(roster, ['Chat'], 'Tools'), ['Chat', 'Tools']);
  assert.deepEqual(toggledTags(roster, ['Chat', 'Tools'], 'Tools'), ['Chat']);
});

test('the tags decide the binding kind, and no binding names a driver', () => {
  const ocr = bindingFor(roster, instance, 'ocr-model', 'OCR', ['Vision.Ocr']);
  assert.equal(ocr.kind, 'CapabilityBindings');
  assert.equal('Driver' in ocr.body, false);
  assert.deepEqual(ocr.body.Capability, { Id: 'Vision.Ocr' });
  assert.deepEqual(ocr.body.Instance, { Id: instance.Id });
  const chat = bindingFor(roster, instance, 'chat-model', 'Chat', ['Chat']);
  assert.equal(chat.kind, 'Bindings');
  assert.equal('Driver' in chat.body, false);
});

test('an image model on a cloud instance connects as image generation', () => {
  const openai = manifest('OpenAI', ['Chat', 'Tools', 'Reasoning', 'Image.Generate'], true);
  const cloud = {
    driver: openai,
    bound: [],
    names: new Set(),
    definitions: [{ Id: 'Image.Generate', Revision: 1 }],
  };
  const tags = suggestedTags(cloud, 'gpt-image-2');
  assert.deepEqual(tags, ['Image.Generate']);
  const made = bindingFor(cloud, { Id: 'OpenAI@Platform', Revision: 1 }, 'gpt-image-2', 'GPT-Image-2', tags);
  assert.equal(made.kind, 'CapabilityBindings');
  assert.equal(made.body.TimeoutSeconds, 300);
  assert.equal(made.body.MaxOutputBytes, 2 ** 24);
  // A moderation model points to no capability the driver serves.
  assert.deepEqual(suggestedTags(cloud, 'omni-moderation-latest'), []);
});

test('a server that binds no models suggests the capability a model name points to', () => {
  const comfy = manifest('ComfyUI', ['Image.Render', 'Video.Generate']);
  const local = { driver: comfy, bound: [], names: new Set(), definitions: [] };
  assert.deepEqual(suggestedTags(local, 'MiniMax-H3-video'), ['Video.Generate']);
  assert.deepEqual(suggestedTags(local, 'workflow'), ['Image.Render']);
});

test('Seed model discovery keeps native IDs, capabilities and limits on the selected instance', () => {
  const seed = manifest('Seed', ['Chat', 'Tools', 'Reasoning', 'ImageInput', 'Image.Generate', 'Video.Generate'], true);
  const image = 'dola-seedream-5-5-261028';
  const video = 'dreamina-seedance-2-5-260628';
  const chat = 'dola-seed-2-1-turbo-260628';
  const discovered = {
    ...roster,
    driver: seed,
    definitions: [
      { Id: 'Image.Generate', Revision: 1 },
      { Id: 'Video.Generate', Revision: 1 },
    ],
    modelDetails: {
      [image]: { Capabilities: ['Image.Generate'] },
      [video]: { Capabilities: ['Video.Generate'] },
      [chat]: { Capabilities: ['Chat', 'Tools'], ContextTokens: 16000, MaxOutputTokens: 4000 },
    },
  };
  const instance = { Id: 'Seed@Johor', Revision: 2 };
  for (const [model, tag] of [
    [image, 'Image.Generate'],
    [video, 'Video.Generate'],
  ]) {
    const tags = suggestedTags(discovered, model);
    assert.deepEqual(tags, [tag]);
    const result = bindingFor(discovered, instance, model, 'binding', tags);
    assert.equal(result.kind, 'CapabilityBindings');
    assert.equal(result.body.Model, model);
    assert.deepEqual(result.body.Instance, { Id: instance.Id });
  }
  assert.deepEqual(suggestedTags(discovered, 'unknown'), []);
  const model = bindingFor(discovered, instance, chat, 'Chat', ['Chat', 'Tools']).body;
  assert.equal(model.ProviderModel, chat);
  assert.equal(model.ContextTokens, 16000);
  assert.equal(model.MaxOutputTokens, 4000);
});

test('model replacements follow the model name or preserve a custom name only for a full change', () => {
  const source = { Id: 'GPT-6.2-Astra', model: 'gpt-6.2-astra' };
  const custom = { ...source, Id: 'Primary' };
  const names = new Set([source.Id, custom.Id]);
  assert.equal(replacementName(source, 'gpt-6.3-astra', names, true), 'GPT-6.3-Astra');
  assert.equal(replacementName(custom, 'gpt-6.3-astra', names, true), 'Primary');
  assert.equal(replacementName(custom, 'gpt-6.3-astra', names, false), 'GPT-6.3-Astra');
  names.add('GPT-6.3-Astra');
  assert.equal(replacementName(source, 'gpt-6.3-astra', names, true), 'GPT-6.3-Astra-2');
});

test('Triton copies the probed tensor contract to the binding and refuses missing metadata', () => {
  const tags = ['Tensor.Infer'],
    driver = manifest('Triton', tags);
  const tensor = {
    Inputs: [{ Name: 'x', Datatype: 'FP32', Shape: [-1, 3, 224, 224] }],
    Outputs: [{ Name: 'result', Datatype: 'FP32', Shape: [-1, 1000] }],
  };
  const service = { ...roster, driver, definitions: [{ Id: tags[0], Revision: 1 }] };
  assert.deepEqual(bindingFor(service, instance, 'classifier', 'DenseNet', tags), { missing: 'classifier' });
  service.modelDetails = { classifier: { Tensor: tensor, Capabilities: tags } };
  const bound = bindingFor(service, instance, 'classifier', 'DenseNet', suggestedTags(service, 'classifier'));
  assert.equal(bound.kind, 'CapabilityBindings');
  assert.deepEqual(bound.body.Parameters, { Contract: tensor });
  assert.equal(bound.body.Capability.Id, tags[0]);
});
