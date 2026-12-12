import test from 'node:test';
import assert from 'node:assert/strict';
import { brief, notice, onShelf, shelves, sourceIcon, toolCall } from '../src/features/sourceMemory/glance.ts';

test('a tool result tells what was asked and what came back', () => {
  const call = toolCall(
    JSON.stringify({
      Call: { Arguments: { Command: 'ls' }, Id: '1', Name: 'Exec' },
      Result: { CallId: '1', Content: { ExitCode: 0, Stdout: 'a.txt\n', Stderr: '' }, IsError: false },
    }),
  );
  assert.deepEqual(call, { name: 'Exec', asked: 'ls', hint: 'ls', returned: 'a.txt\n', failed: false });
});

test('records of an earlier Protocol are told as well', () => {
  const call = toolCall(
    '{"call":{"arguments":{"pattern":"*.rs","limit":5},"id":"1","name":"Glob"},"result":{"content":["a.rs"],"isError":true}}',
  );
  assert.equal(call.name, 'Glob');
  assert.equal(call.asked, 'pattern: *.rs\nlimit: 5');
  assert.equal(call.hint, '*.rs · 5');
  assert.equal(call.failed, true);
  for (const text of ['ls', '{', '{"a":1}', '[]']) assert.equal(toolCall(text), undefined);
});

test('the end of a Job or a Subagent is no word of the person', () => {
  const ended = notice('{"JobId":"j","State":"Failed","Summary":"{\\"Text\\":\\"\\",\\"Signal\\":9}"}');
  assert.equal(ended.of, 'Job');
  assert.equal(ended.state, 'Failed');
  assert.equal(ended.text, '');
  assert.match(ended.record, /"Signal": 9/);
  assert.equal(notice('{"agentId":"a","state":"completed"}').state, 'Completed');
  assert.equal(notice('{"JobId":"j","State":"Failed","Summary":"stopped"}').text, 'stopped');
  for (const text of ['你好', '{"JobId":"j"}', '{']) assert.equal(notice(text), undefined);
});

test('every kind has one shelf and an icon', () => {
  for (const Kind of ['Message', 'ToolResult', 'Document', 'CuratedNote']) {
    assert.equal(shelves.filter((shelf) => onShelf(shelf, Kind)).length, 1);
    assert.ok(sourceIcon({ Kind, Actor: 'User' }));
  }
  assert.equal(brief(' a\n  b '), 'a b');
});
