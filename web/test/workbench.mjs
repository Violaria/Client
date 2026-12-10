import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { Workbench, encode, decode } from '../src/features/workbench/model.ts';
import { decide, Notices } from '../src/features/workbench/notification.ts';

const json = (path) => JSON.parse(readFileSync(new URL(path, import.meta.url), 'utf8'));

/** Runs one shared workbench case, as cli/tests/workbench.rs does. */
function play(entry) {
  const workbench = Workbench.create(entry.start);
  for (const step of entry.steps) {
    switch (step.op) {
      case 'split':
        workbench.split(step.direction, step.view);
        break;
      case 'show':
        workbench.show(step.view);
        break;
      case 'reveal':
        workbench.reveal(step.view);
        break;
      case 'closePane':
        workbench.closePane();
        break;
      case 'addTab':
        workbench.addTab(step.view);
        break;
      case 'addSpace':
        workbench.addSpace(step.view);
        break;
      case 'cycleTab':
        workbench.cycleTab(step.offset);
        break;
      case 'cycleSpace':
        workbench.cycleSpace(step.offset);
        break;
      case 'closeTab':
        workbench.closeTab(step.tab);
        break;
      case 'closeSpace':
        workbench.closeSpace(step.space);
        break;
      case 'selectTab':
        workbench.selectTab(step.tab);
        break;
      case 'settle':
        workbench.settle(step.tab, step.now);
        break;
      case 'recall':
        workbench.recall(step.items);
        break;
      case 'jump':
        workbench.jump(step.subject);
        break;
      default:
        throw Error(`unknown step ${step.op}`);
    }
  }
  return workbench;
}
const outcome = (workbench) => ({
  saved: JSON.parse(JSON.stringify(encode(workbench))),
  focused: workbench.focusedView() ?? null,
  listed: workbench.listedTabs().map((tab) => tab.id),
});

test('the shared workbench cases hold for the page as for the terminal', () => {
  for (const entry of json('../../fixtures/workbench.json').cases) {
    assert.deepEqual(outcome(play(entry)), entry.expected, entry.name);
  }
});

test('a layout the terminal saved reads back unchanged, and an unusable one is a fault', () => {
  for (const entry of json('../../fixtures/workbench.json').cases) {
    const restored = decode(entry.expected.saved);
    assert.deepEqual(JSON.parse(JSON.stringify(encode(restored))), entry.expected.saved);
    // A new pane of a restored tab takes an id no pane holds.
    const tab = restored.activeTab();
    const before = Math.max(...tab.views.keys());
    assert.ok(restored.split('vertical', { kind: 'attention' }) > before);
  }
  const saved = json('../../fixtures/workbench.json').cases[0].expected.saved;
  const broken = [
    { ...saved, version: 2 },
    { ...saved, spaces: [] },
    { ...saved, active: 'missing' },
    { ...saved, spaces: [{ ...saved.spaces[0], tabs: [{ ...saved.spaces[0].tabs[0], focus: 9 }] }] },
    { ...saved, spaces: [{ ...saved.spaces[0], tabs: [{ ...saved.spaces[0].tabs[0], views: {} }] }] },
    {
      ...saved,
      spaces: [
        {
          ...saved.spaces[0],
          tabs: [{ ...saved.spaces[0].tabs[0], views: { 2: { kind: 'session' }, 3: { kind: 'attention' } } }],
        },
      ],
    },
    null,
  ];
  for (const value of broken) assert.throws(() => decode(value), { code: 'workbench.layout' });
});

test('the Protocol notification cases hold for the page', () => {
  const cases = json('../../vendor/armillaryProtocolTypescript/attentionNotifications.json').cases;
  assert.ok(cases.length > 0);
  for (const entry of cases) {
    const decision = decide(entry.event, entry.viewing ?? null);
    assert.deepEqual({ notify: decision.notify, markSeen: decision.markSeen }, entry.expected, entry.name);
  }
});

test('notices show one at a time and give way when their item goes', () => {
  const item = (id, kind) => ({
    id,
    sequence: '1',
    kind,
    subject: { kind: 'run', sessionId: 's', runId: 'r' },
    reason: 'run.completed',
    createdAt: '2026-11-13T00:00:00Z',
  });
  const notices = new Notices();
  notices.push(item('a', 'approval'), 0);
  notices.push(item('b', 'completed'), 0);
  assert.equal(notices.visible().id, 'a');
  notices.tick(7999);
  assert.equal(notices.visible().id, 'a');
  notices.tick(8000);
  assert.equal(notices.visible().id, 'b');
  notices.retire('b', 9000);
  assert.equal(notices.visible(), null);
  for (let index = 0; index < 12; index++) notices.push(item(`q${index}`, 'completed'), 10000);
  assert.equal(notices.waiting(), 8);
});
