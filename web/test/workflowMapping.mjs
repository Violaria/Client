import assert from 'node:assert/strict';
import test from 'node:test';
import { modeOf, pointers, referencedSteps } from '../src/features/configuration/mapping.ts';

test('mapping values open in the mode that produced them', () => {
  assert.equal(modeOf({ $input: '/task' }, false), 'input');
  assert.equal(modeOf({ $step: 'refine', pointer: '/result' }, false), 'step');
  assert.equal(modeOf({ $step: 'refine' }, false), 'json');
  assert.equal(modeOf({ $input: '/a', extra: 1 }, false), 'json');
  assert.equal(modeOf({ $literal: { $input: 'kept' } }, false), 'json');
  assert.equal(modeOf({ task: { $input: '/task' } }, false), 'object');
  assert.equal(modeOf([1], false), 'array');
  assert.equal(modeOf('', false), 'text');
  assert.equal(modeOf(2, false), 'number');
  assert.equal(modeOf(false, false), 'boolean');
  assert.equal(modeOf(null, false), 'null');
  assert.equal(modeOf(null, true), 'none');
  assert.equal(modeOf(undefined, true), 'none');
});

test('step references found in mappings become implied dependencies', () => {
  const input = {
    approved: { $step: 'deliver', pointer: '' },
    list: [{ $step: 'refine', pointer: '/iterations' }, { $input: '/task' }],
    kept: { $literal: { $step: 'ignored', pointer: '' } },
  };
  assert.deepEqual([...referencedSteps({ $step: 'route', pointer: '' }, referencedSteps(input))].sort(), [
    'deliver',
    'refine',
    'route',
  ]);
});

test('pointer suggestions follow declared properties with escaped segments', () => {
  const schema = { properties: { result: { properties: { 'a/b': {}, 't~x': {} } }, status: {} } };
  assert.deepEqual(pointers(schema), ['/result', '/result/a~1b', '/result/t~0x', '/status']);
  assert.deepEqual(pointers(undefined), []);
});
