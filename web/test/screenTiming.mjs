import test from 'node:test';
import assert from 'node:assert/strict';
import { screenGuide, screenShown, screenTiming, screenUse } from '../src/features/conversation/screenTiming.ts';
test('only display measured intervals of successful screen operations', () => {
  const t = (key) => key;
  const Screen = { Number: 7, ObservationMs: 408, Stable: false, FrameToCallMs: 360, ActionMs: 95 };
  const op = { Name: 'PhoneObserve', Content: { Screen } };
  assert.equal(screenTiming(op, t).label, '#7 · 408 ms · screenUnsettled');
  op.Name = 'PhoneTap';
  assert.deepEqual(screenTiming(op, t), { label: '#7 · 360 + 95 ms', hint: 'screenTimeTap' });
  for (const Name of ['PhoneSwipe', 'PhoneKey', 'PhoneInput']) {
    assert.deepEqual(screenTiming({ ...op, Name }, t), { label: '#7 · 360 + 95 ms', hint: 'commandDuration' });
  }
  assert.equal(screenTiming({ ...op, IsError: true }, t), undefined);
  assert.equal(screenTiming({ ...op, Name: 'Read' }, t), undefined);
  for (const value of [-1, null, '123', Infinity, 1.1]) {
    Screen.ActionMs = value;
    assert.equal(screenTiming(op, t), undefined);
  }
});

test('usage distinguishes preview, half, exhaustion and the explicit end of a loop', () => {
  const t = (key) => key;
  const Loop = { Mode: 'Guide', Steps: 2, StepLimit: 3, Half: true, UsedMs: 950, LimitMs: 15000 };
  const op = {
    Name: 'ScreenStep',
    Content: { Preview: true, Screen: { Loop, Number: 1, FrameToCallMs: 6, ActionMs: 12 } },
  };
  assert.match(screenTiming(op, t).label, /screenFieldPreviewOnly.*screenFieldGuide.*screenFieldLoopHalf.*#1/);
  Loop.Steps = 3;
  Loop.Exhausted = true;
  assert.match(screenTiming(op, t).label, /screenFieldLoopLimit/);
  Loop.Ended = true;
  assert.match(screenTiming(op, t).label, /screenFieldLoopEnd/);
  Loop.Mode = 'unrecognized';
  assert.doesNotMatch(screenTiming(op, t).label, /unrecognized|screenFieldLoopEnd/);
});

test('a preview summarizes geometry and shows what the model says, never what it types', () => {
  const label = (Kind) =>
    screenTiming(
      {
        Name: 'ScreenStep',
        Content: {
          Preview: true,
          Kind,
          Text: 'private',
          Point: { X: 1, Y: 5 },
          End: { X: 6, Y: 2 },
          DurationMs: 600,
          Screen: { Number: 2, FrameToCallMs: 7, ActionMs: 4 },
        },
      },
      (key) => key,
    ).label;
  assert.match(label('Drag'), /screenStepDrag \(1, 5\) → \(6, 2\) 600 ms/);
  for (const kind of ['Type', 'private']) assert.doesNotMatch(label(kind), /private/);
  assert.match(label('Say'), /screenStepSay .*private/);
});

test('guide geometry is bound to one observed frame, never text or live input', () => {
  const content = {
    Preview: true,
    Applied: false,
    Mode: 'Guide',
    Kind: 'Touch',
    Frame: { Number: 4, Width: 41, Height: 55 },
    Screen: { Number: 4 },
    Contacts: [{ Start: { X: 1, Y: 2 }, End: { X: 36, Y: 54 } }, { Start: { X: 8, Y: 9 } }],
    GuideColor: 'Blue',
    Text: 'private',
  };
  const plan = (extra) => screenGuide({ Name: 'ScreenStep', Content: { ...content, ...extra } });
  const g = plan({});
  assert.equal(g.paths.length, 2);
  assert.deepEqual(g.paths[0], { start: { x: 1.5, y: 2.5 }, end: { x: 36.5, y: 54.5 } });
  assert.equal(g.picture, undefined);
  assert.ok(!JSON.stringify(g).includes('private'));
  assert.equal(plan({ Mode: 'DryRun', GuideColor: 'url(private)' }).color, '#ffb322');
  for (const bad of [
    { Mode: 'Drive' },
    { Applied: true },
    { Preview: false },
    { Kind: 'Type' },
    { Screen: { Number: 3 } },
    { Contacts: [null] },
    { Contacts: [{ Start: { X: 41, Y: 0 } }] },
    { Picture: { Id: 'image', MediaType: 'image/svg+xml' } },
  ])
    assert.equal(plan(bad), undefined);
  const Picture = { Id: 'image', MediaType: 'image/jpeg', Metadata: { Origin: 'PhoneObserve' } };
  assert.deepEqual(plan({ Picture }).picture, Picture);
});

test('a wait shows the sampled duration after execution and the requested range before it', () => {
  const wait = (extra) =>
    screenTiming(
      {
        Name: 'ScreenStep',
        Content: {
          Kind: 'Wait',
          DurationMs: 30,
          MaximumMs: 70,
          Screen: { Number: 1, FrameToCallMs: 5, ActionMs: 6 },
          ...extra,
        },
      },
      (key) => key,
    ).label;
  assert.match(wait({ Preview: true }), /30–70 ms/);
  assert.match(wait({ WaitMs: 53 }), /53 ms/);
});

test('a step on a computer names the request and never the typed text', () => {
  const t = (key) => key;
  const Loop = { Mode: 'Drive', Steps: 2, StepLimit: 256, UsedMs: 950, LimitMs: 600000 };
  const Picture = { Id: 'x', MediaType: 'image/jpeg', Metadata: { Origin: 'ScreenOperate' } };
  const result = { Name: 'ScreenOperate', Content: { Delivered: true, Loop, Picture } };
  const call = (Action) => ({ Name: 'ScreenOperate', Arguments: { Screen: 's', Action } });
  const click = screenUse(call({ Kind: 'Click', Point: { X: 3, Y: 4 } }), result, t).label;
  assert.match(click, /^phoneTap \(3, 4\) · screenFieldDrive/);
  assert.doesNotMatch(screenUse(call({ Kind: 'Type', Text: 'private' }), undefined, t).label, /private/);
  assert.equal(screenUse({ Name: 'Read', Arguments: {} }, result, t), undefined);

  assert.match(screenUse(call({ Kind: 'Key', Name: 'Win+R' }), result, t).label, /^phoneKey Win\+R · /);
  const seen = { Name: 'ScreenObserve', Content: { Width: 1568, Height: 882 } };
  assert.equal(screenUse({ Name: 'ScreenObserve', Arguments: {} }, seen, t).label, '1568 × 882');

  assert.equal(screenShown(result), Picture);
  assert.equal(screenShown({ ...result, IsError: true }), undefined);
  assert.equal(screenShown({ ...result, Name: 'ScreenObserve' }), undefined);
});

test('a preview on a computer is marked on the picture the step refers to', () => {
  const Picture = { Id: 'kept', MediaType: 'image/jpeg', Metadata: { Origin: 'ScreenObserve' } };
  const Content = {
    Delivered: false,
    Preview: true,
    Mode: 'Guide',
    GuideColor: 'Crimson',
    Frame: { Number: 3, Width: 400, Height: 200 },
    Picture,
    Action: { Kind: 'Drag', Point: { X: 1, Y: 2 }, End: { X: 9, Y: 8 } },
  };
  const plan = (extra) => screenGuide({ Name: 'ScreenOperate', Content: { ...Content, ...extra } });
  const found = plan({});
  assert.deepEqual(found.paths, [{ start: { x: 1.5, y: 2.5 }, end: { x: 9.5, y: 8.5 } }]);
  assert.equal(found.picture, Picture);
  assert.equal(found.color, '#f53c60');
  assert.equal(plan({ Delivered: true }), undefined);
  assert.equal(plan({ Mode: 'Drive' }), undefined);
  assert.equal(plan({ Action: { Kind: 'Key', Name: 'Enter' } }), undefined);
  assert.equal(plan({ Picture: { ...Picture, Metadata: { Origin: 'PhoneObserve' } } }), undefined);
});
