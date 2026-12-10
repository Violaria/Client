import assert from 'node:assert/strict';
import { test } from 'node:test';
import { displayPrompt, promptDiff } from '../src/features/conversation/promptDiff.ts';

test('template changes retain matching lines between edits and preserve the final newline', () => {
  assert.deepEqual(promptDiff('start\nold\nshared\nold last', 'start\nnew\nshared\nnew last\n'), [
    { kind: 'equal', text: 'start' },
    { kind: 'removed', text: 'old' },
    { kind: 'added', text: 'new' },
    { kind: 'equal', text: 'shared' },
    { kind: 'removed', text: 'old last' },
    { kind: 'added', text: 'new last' },
    { kind: 'added', text: '' },
  ]);
});

test('large comparisons use the two-template view without building a large diff matrix', () => {
  assert.equal(promptDiff('old\n'.repeat(600), 'new\n'.repeat(600)), null);
  assert.equal(promptDiff('old\n'.repeat(2001), 'small'), null);
});

test('prompt display exposes directional and terminal controls as text', () => {
  assert.equal(displayPrompt('中文\t\n\u202E\u001B'), '中文\t\n\\u202e\\u001b');
});
