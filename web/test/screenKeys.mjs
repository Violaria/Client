import test from 'node:test';
import assert from 'node:assert/strict';
import { screenKeys } from '../src/features/devices/screenKeys.ts';

test('viewer shortcuts honor focus, IME, repeat and a one second double Escape', () => {
  const key = screenKeys();
  const other = screenKeys();
  const esc = { key: 'Escape' };
  assert.equal(key(esc, 0), 'First');
  assert.equal(key({ ...esc, repeat: true }, 1), 'Held');
  assert.equal(other(esc, 2), 'First');
  assert.equal(key(esc, 1000), 'Pause');
  assert.equal(other(esc, 1003), 'First');
  assert.equal(key(esc, 1020), 'First');
  assert.equal(key({ key: 'x' }, 1022), undefined);
  assert.equal(key(esc, 1024), 'First');
  const space = { ctrlKey: true, code: 'Space' };
  for (const flag of ['isComposing', 'metaKey', 'altKey', 'shiftKey', 'repeat', 'defaultPrevented']) {
    assert.equal(key({ ...space, [flag]: true }, 1026), undefined);
  }
  assert.equal(key(space, 1030), 'Toggle');
});
