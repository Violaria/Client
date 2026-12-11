import test from 'node:test';
import assert from 'node:assert/strict';
import { instanceName, instanceNameProblem, instanceText } from '../src/features/configuration/instanceName.ts';

const id = '0b5c1d8e-4f1a-4c2b-9e3d-7a6f5e4d3c2b';
const saved = [
  { id, revision: 1, driver: 'Seed', displayName: 'Johor' },
  { id, revision: 2, driver: 'Seed', displayName: 'Platform' },
  { id: 'DeepSeek@Platform', revision: 1, driver: 'DeepSeek' },
];

test('an instance shows its newest name with its driver, whatever revision a reference pins', () => {
  assert.equal(instanceText(id, saved), 'Platform · Seed');
  assert.equal(instanceText('DeepSeek@Platform', saved), 'Platform · DeepSeek');
  assert.equal(instanceText('missing', saved), 'missing');
  assert.deepEqual(instanceName({ id }), { label: id });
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
