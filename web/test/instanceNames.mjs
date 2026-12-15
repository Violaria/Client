import test from 'node:test';
import assert from 'node:assert/strict';
import { instanceName, instanceNameProblem, instanceText } from '../src/features/configuration/instanceName.ts';

const id = '0b5c1d8e-4f1a-4c2b-9e3d-7a6f5e4d3c2b';
const saved = [
  { Id: id, Revision: 1, Driver: 'Seed', DisplayName: 'Johor' },
  { Id: id, Revision: 2, Driver: 'Seed', DisplayName: 'Platform' },
  { Id: 'DeepSeek@Platform', Revision: 1, Driver: 'DeepSeek' },
];

test('an instance shows its newest name with its driver, whatever revision a reference pins', () => {
  assert.equal(instanceText(id, saved), 'Platform · Seed');
  assert.equal(instanceText('DeepSeek@Platform', saved), 'Platform · DeepSeek');
  assert.equal(instanceText('missing', saved), 'missing');
  assert.deepEqual(instanceName({ Id: id }), { label: id });
});

test('a new instance needs a name that no instance of its driver has', () => {
  assert.equal(instanceNameProblem('Platform', 'Seed', saved), 'instanceTaken');
  assert.equal(instanceNameProblem('Johor', 'Seed', saved), undefined);
  assert.equal(instanceNameProblem('Platform', 'OpenAI', saved), undefined);
  assert.equal(instanceNameProblem('Local GPU', 'vLLM', saved), undefined);
  assert.equal(instanceNameProblem(' Local', 'vLLM', saved), 'instanceLabelInvalid');
  assert.equal(instanceNameProblem('', 'vLLM', saved), 'instanceLabelInvalid');
  assert.equal(instanceNameProblem('x'.repeat(65), 'vLLM', saved), 'instanceLabelInvalid');
});

test('model brands are labels and preserve instance IDs and operator names', () => {
  for (const [Driver, badge] of [
    ['Meta', 'Muse'],
    ['LMStudio', 'LM Studio'],
    ['llama.cpp', 'llama.cpp'],
    ['MLX', 'MLX'],
    ['SGLang', 'SGLang'],
  ]) {
    const item = { Id: id, Revision: 1, Driver, DisplayName: 'Meta' };
    assert.deepEqual(instanceName(item), { label: 'Meta', badge });
    assert.equal(instanceNameProblem('Meta', Driver, [item]), 'instanceTaken');
    assert.equal(instanceText(id, [item]), 'Meta · ' + badge);
    assert.equal(item.Driver, Driver);
  }
});
