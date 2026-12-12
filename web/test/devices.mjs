import test from 'node:test';
import assert from 'node:assert/strict';
import { platformName, renameProblem, shownOrder } from '../src/features/devices/names.ts';

const devices = [
  { Id: 'a', Number: 3, Name: 'LILIES', Online: false },
  { Id: 'b', Number: 1, Name: 'DESKTOP', Online: true },
  { Id: 'c', Number: 2, Name: 'DESKTOP-2', Online: false },
];

test('a device takes a name that no other device of the principal has', () => {
  assert.equal(renameProblem(devices, 'a', '书房'), undefined);
  assert.equal(renameProblem(devices, 'a', '  书房 '), undefined);
  assert.equal(renameProblem(devices, 'a', 'DESKTOP'), 'taken');
  assert.equal(renameProblem(devices, 'a', ' DESKTOP-2 '), 'taken');
  // Names are compared exactly, as the Host compares them.
  assert.equal(renameProblem(devices, 'a', 'desktop'), undefined);
});

test('an empty or unchanged name renames nothing', () => {
  assert.equal(renameProblem(devices, 'a', ''), 'empty');
  assert.equal(renameProblem(devices, 'a', '   '), 'empty');
  assert.equal(renameProblem(devices, 'a', 'LILIES'), 'unchanged');
  assert.equal(renameProblem(devices, 'a', ' LILIES '), 'unchanged');
});

test('platforms are spelled as their makers spell them', () => {
  assert.equal(platformName('Macos'), 'macOS');
  assert.equal(platformName('Windows'), 'Windows');
  assert.equal(platformName('Linux'), 'Linux');
});

test('devices are shown in the order of their numbers', () => {
  assert.deepEqual(
    shownOrder(devices).map((device) => device.Id),
    ['b', 'c', 'a'],
  );
});
