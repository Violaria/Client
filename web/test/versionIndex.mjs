import test from 'node:test';
import assert from 'node:assert/strict';
import { groupEntries } from '../src/features/configuration/versions.ts';

const entry = (id, revision) => ({ key: `${id}:${revision}`, id, revision, current: false, select() {} });

test('the version index lists each ID once in first-seen order with ascending revisions', () => {
  const groups = groupEntries([entry('Chunked', 2), entry('Automatic', 1), entry('Chunked', 1), entry('Chunked', 3)]);
  assert.deepEqual(
    groups.map((group) => [group.id, group.entries.map((item) => item.revision)]),
    [
      ['Chunked', [1, 2, 3]],
      ['Automatic', [1]],
    ],
  );
  assert.deepEqual(
    groupEntries([{ key: 'research', id: 'research', label: 'Research', current: true, select() {} }])[0].entries
      .length,
    1,
  );
});
