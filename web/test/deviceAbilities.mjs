import test from 'node:test';
import assert from 'node:assert/strict';
import { USUAL, switched } from '../src/features/configuration/deviceAbilities.ts';

test('operating a screen and watching it are granted together', () => {
  assert.ok(!USUAL.includes('Watch') && !USUAL.includes('Operate'));
  assert.deepEqual(switched(['Shell'], 'Operate'), ['Shell', 'Watch', 'Operate']);
  assert.deepEqual(switched(['Watch', 'Operate'], 'Watch'), []);
  assert.deepEqual(switched(['Watch', 'Operate'], 'Operate'), ['Watch']);
});
