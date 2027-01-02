import test from 'node:test';
import assert from 'node:assert/strict';
import { operating, voiceShortcut } from '../src/features/voice/shortcuts.ts';
test('voice shortcuts require deliberate presses in the same session', () => {
  const handle = voiceShortcut();
  const key = { key: 'Escape' };
  assert.equal(handle(key, false, 0), false);
  assert.equal(handle(key, true, 1), false);
  assert.equal(handle({ ...key, repeat: true }, true, 200), false);
  assert.equal(handle(key, true, 1002), false);
  assert.equal(handle({ ...key, defaultPrevented: true }, true, 1100), false);
  assert.equal(handle(key, true, 1200), false);
  assert.equal(handle(key, true, 2200), true);
  const toggle = { ctrlKey: true, altKey: true, code: 'KeyV', getModifierState: () => false };
  assert.equal(handle(toggle, false, 2300), true);
  assert.equal(handle({ ...toggle, isComposing: true }, true, 2400), false);
  assert.equal(handle({ ...toggle, getModifierState: () => true }, true, 2500), false);
});

test('work on a device is told from other work by its calls since the last message', () => {
  const said = { Role: 'User', Blocks: [{ Text: 'go' }] };
  const call = (Name) => ({ Role: 'Assistant', Blocks: [{ ToolCall: { Id: '1', Name, Arguments: {} } }] });
  const answer = { Role: 'User', Blocks: [{ ToolResult: { CallId: '1' } }] };
  assert.equal(operating([said, call('ScreenOperate'), answer]), true);
  assert.equal(operating([said, call('PhoneObserve')]), true);
  assert.equal(operating([said, call('Bash'), answer]), false);
  assert.equal(operating([said, call('ScreenOperate'), answer, said, call('Read')]), false);
});
