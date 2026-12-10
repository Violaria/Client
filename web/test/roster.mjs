import test from 'node:test';
import assert from 'node:assert/strict';
import {
  bindingFor,
  driversFor,
  proposedDriver,
  rosterTags,
  suggestedTags,
  toggledTags,
} from '../src/features/configuration/roster.ts';

const manifest = (id, family, capabilities, models = false) => ({
  id,
  family,
  version: '1',
  protocol: id,
  capabilities,
  remoteCancellation: false,
  ...(models ? { modelRecipes: { version: '1', profiles: ['agent'] } } : {}),
});
const vllm = manifest('vLLM', 'openaiCompatible', ['chat', 'tools', 'reasoning'], true);
const family = [
  vllm,
  manifest('vLLM-Vision', 'openaiCompatible', ['vision.describe']),
  manifest('MiniCPM-OCR', 'openaiCompatible', ['vision.ocr']),
  manifest('OpenAI-Embeddings', 'openaiCompatible', ['text.embedding']),
];
const roster = {
  driver: vllm,
  family,
  bound: [],
  names: new Set(),
  definitions: [
    { id: 'vision.ocr', revision: 2 },
    { id: 'vision.describe', revision: 1 },
  ],
};
const instance = { id: 'vLLM@Local', revision: 3 };

test('a chat server offers the capabilities of its family and proposes the driver by tag', () => {
  assert.deepEqual(rosterTags(roster), [
    'chat',
    'tools',
    'reasoning',
    'vision.describe',
    'vision.ocr',
    'text.embedding',
  ]);
  assert.deepEqual(suggestedTags(roster, 'Qwen3-32B'), ['chat', 'tools', 'reasoning']);
  assert.deepEqual(suggestedTags(roster, 'MiniCPM-V-4.5-OCR'), ['vision.ocr']);
  assert.equal(proposedDriver(roster, ['vision.ocr']).id, 'MiniCPM-OCR');
  assert.equal(proposedDriver(roster, ['chat', 'tools']).id, 'vLLM');
  assert.deepEqual(
    driversFor(roster, ['vision.describe']).map((driver) => driver.id),
    ['vLLM-Vision'],
  );
});

test('a capability tag replaces the model tags and a model tag replaces the capability', () => {
  assert.deepEqual(toggledTags(roster, ['chat', 'tools'], 'vision.describe'), ['vision.describe']);
  assert.deepEqual(toggledTags(roster, ['vision.describe'], 'chat'), ['chat']);
  assert.deepEqual(toggledTags(roster, ['chat'], 'tools'), ['chat', 'tools']);
  assert.deepEqual(toggledTags(roster, ['chat', 'tools'], 'tools'), ['chat']);
});

test('a binding names its driver only when it is not the instance driver', () => {
  const ocr = bindingFor(roster, instance, 'ocr-model', 'OCR', ['vision.ocr'], proposedDriver(roster, ['vision.ocr']));
  assert.equal(ocr.kind, 'capabilityBindings');
  assert.equal(ocr.body.driver, 'MiniCPM-OCR');
  assert.deepEqual(ocr.body.capability, { id: 'vision.ocr', revision: 2 });
  assert.deepEqual(ocr.body.instance, instance);
  const chat = bindingFor(roster, instance, 'chat-model', 'Chat', ['chat'], vllm);
  assert.equal(chat.kind, 'bindings');
  assert.equal('driver' in chat.body, false);
});

test('an image model on a cloud instance connects as image generation with the family image driver', () => {
  const openai = manifest('OpenAI', 'openai', ['chat', 'tools', 'reasoning'], true);
  const cloud = {
    driver: openai,
    family: [openai, manifest('OpenAI-Images', 'openai', ['image.generate'])],
    bound: [],
    names: new Set(),
    definitions: [{ id: 'image.generate', revision: 1 }],
  };
  const tags = suggestedTags(cloud, 'gpt-image-2');
  assert.deepEqual(tags, ['image.generate']);
  assert.equal(proposedDriver(cloud, tags).id, 'OpenAI-Images');
  const made = bindingFor(
    cloud,
    { id: 'OpenAI@Platform', revision: 1 },
    'gpt-image-2',
    'GPT-Image-2',
    tags,
    proposedDriver(cloud, tags),
  );
  assert.equal(made.body.driver, 'OpenAI-Images');
  assert.equal(made.body.timeoutSeconds, 300);
  assert.equal(made.body.maxOutputBytes, 2 ** 24);
  // A moderation model matches no driver of the family.
  assert.deepEqual(suggestedTags(cloud, 'omni-moderation-latest'), []);
});

test('Seed model discovery keeps native IDs, capabilities and limits on the selected instance', () => {
  const seed = manifest('Seed', 'seed', ['chat', 'tools', 'reasoning', 'imageInput'], true);
  const image = 'dola-seedream-5-5-261028';
  const video = 'dreamina-seedance-2-5-260628';
  const chat = 'dola-seed-2-1-turbo-260628';
  const discovered = {
    ...roster,
    driver: seed,
    family: [
      seed,
      manifest('Seed-Images', 'seed', ['image.generate']),
      manifest('Seed-Video', 'seed', ['video.generate']),
    ],
    definitions: [
      { id: 'image.generate', revision: 1 },
      { id: 'video.generate', revision: 1 },
    ],
    modelDetails: {
      [image]: { capabilities: ['image.generate'] },
      [video]: { capabilities: ['video.generate'] },
      [chat]: { capabilities: ['chat', 'tools'], contextTokens: 16000, maxOutputTokens: 4000 },
    },
  };
  const instance = { id: 'Seed@Johor', revision: 2 };
  for (const [model, tag, driver] of [
    [image, 'image.generate', 'Seed-Images'],
    [video, 'video.generate', 'Seed-Video'],
  ]) {
    const tags = suggestedTags(discovered, model);
    assert.deepEqual(tags, [tag]);
    const result = bindingFor(discovered, instance, model, 'binding', tags, proposedDriver(discovered, tags));
    assert.equal(result.body.driver, driver);
    assert.equal(result.body.model, model);
    assert.deepEqual(result.body.instance, instance);
  }
  assert.deepEqual(suggestedTags(discovered, 'unknown'), []);
  const model = bindingFor(discovered, instance, chat, 'chat', ['chat', 'tools'], seed).body;
  assert.equal(model.providerModel, chat);
  assert.equal(model.contextTokens, 16000);
  assert.equal(model.maxOutputTokens, 4000);
});
