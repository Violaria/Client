import assert from 'node:assert/strict';
import test from 'node:test';
import { modeOf, pointers, referencedSteps } from '../src/features/configuration/mapping.ts';

test('mapping values open in the mode that produced them', () => {
  assert.equal(modeOf({ $Input: '/task' }, false), 'input');
  assert.equal(modeOf({ $Step: 'refine', Pointer: '/Result' }, false), 'step');
  assert.equal(modeOf({ $Step: 'refine' }, false), 'json');
  assert.equal(modeOf({ $Input: '/a', extra: 1 }, false), 'json');
  assert.equal(modeOf({ $Literal: { $Input: 'kept' } }, false), 'json');
  assert.equal(modeOf({ Task: { $Input: '/task' } }, false), 'object');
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
    Approved: { $Step: 'deliver', Pointer: '' },
    list: [{ $Step: 'refine', Pointer: '/iterations' }, { $Input: '/task' }],
    kept: { $Literal: { $Step: 'ignored', Pointer: '' } },
  };
  assert.deepEqual([...referencedSteps({ $Step: 'Route', Pointer: '' }, referencedSteps(input))].sort(), [
    'Route',
    'deliver',
    'refine',
  ]);
});

test('pointer suggestions follow declared properties with escaped segments', () => {
  const schema = { properties: { Result: { properties: { 'a/b': {}, 't~x': {} } }, Status: {} } };
  assert.deepEqual(pointers(schema), ['/Result', '/Result/a~1b', '/Result/t~0x', '/Status']);
  assert.deepEqual(pointers(undefined), []);
});
