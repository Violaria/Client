import { test } from 'node:test';
import assert from 'node:assert/strict';
import { component, available, readScreen, saveScreen } from '../src/features/devices/screenDirectory.ts';

const scan = { TargetId: 'lab', BindingRevision: 2 };
const offer = (Role, Driver, Endpoint) => ({
  Role,
  Driver,
  Endpoint,
  Title: 'Component',
  Capabilities: [],
  Parameters: [],
});
const items = [
  offer('Source', 'Canvas', 'image'),
  offer('Input', 'First', 'tool'),
  offer('Input', 'Another', 'tool'),
  offer('Extra', 'Overlay', 'extra'),
];
items[2].Parameters.push({ Name: 'Layout', Default: 'A', Choices: ['A', 'B'] });
const draft = {
  ...scan,
  Revision: 3,
  Name: 'Work',
  Source: component(items[0]),
  Input: component(items[2]),
  Extras: [component(items[3])],
};
test('a replacement backend supplies its own settings without a device list in the console', async () => {
  const api = {
    async request(route, request) {
      if (route.operation === 'ScanScreens') {
        assert.deepEqual(request, scan);
        return { Catalog: { Items: items }, Configuration: draft };
      }
      assert.equal(route.operation, 'ConfigureScreen');
      assert.deepEqual(request, draft);
      return { ...draft, Revision: 4 };
    },
  };
  const { Configuration, Catalog } = await readScreen(api, scan);
  assert.equal(Configuration.Input.Settings.Layout, 'A');
  assert.ok(available(Catalog.Items, Configuration));
  assert.equal((await saveScreen(api, Configuration)).Revision, 4);
});
test('lost endpoint, replaced settings, missing extras and late responses cannot change a selection', async () => {
  assert.ok(!available(items.slice(0, 3), draft));
  assert.ok(
    !available(
      items.filter((i) => i.Driver !== 'Another'),
      draft,
    ),
  );
  assert.ok(!available(items, { ...draft, Input: { ...draft.Input, Settings: { Layout: 'C' } } }));
  assert.ok(!available(items, { ...draft, Input: { ...draft.Input, Endpoint: 'new' } }));
  await assert.rejects(
    readScreen(
      { request: async () => ({ Catalog: { Items: items }, Configuration: draft }) },
      { ...scan, BindingRevision: 3 },
    ),
  );
  await assert.rejects(saveScreen({ request: async () => draft }, draft));
});

test('screen ownership and the paired node are independent, with source collisions local to a node', async () => {
  const { discover, assign, removeScreen, targets, register, forgetRecord } =
    await import('../src/features/devices/screenDirectory.ts');
  const device = { Id: 'receiver', Name: 'Desk' };
  const assignment = { NodeId: 'peer', DeviceId: device.Id, Configuration: { ...draft, TargetId: 'screen-demo' } };
  const routes = [];
  const api = {
    async request(route, body) {
      routes.push(route.operation);
      switch (route.operation) {
        case 'RegisterScreenDevice':
          assert.deepEqual(body, { Name: device.Name });
          return device;
        case 'ListScreenTargets':
          return { Devices: [device], Pending: [], Targets: [assignment], Inputs: [] };
        case 'DiscoverScreens':
          return { Items: [...items, offer('Source', 'Canvas', 'second')] };
        case 'AssignScreen':
          assert.deepEqual(body, assignment);
          return { ...assignment, Configuration: { ...assignment.Configuration, Revision: 4 } };
        case 'RemoveScreen':
          assert.equal(body.Revision, 3);
          return body;
        case 'ForgetScreenDevice':
          assert.equal(body.DeviceId, device.Id);
          return body;
        default:
          assert.fail();
      }
    },
  };
  assert.deepEqual(await register(api, device.Name), device);
  const directory = await targets(api);
  const occupied = await discover(api, 'peer', undefined, directory.Targets);
  assert.equal(available(occupied.Catalog.Items, draft), false);
  assert.ok(occupied.Catalog.Items.some((item) => item.Endpoint === 'second'));
  const other = await discover(api, 'other', undefined, directory.Targets);
  assert.ok(available(other.Catalog.Items, draft));
  const edit = await discover(api, 'peer', assignment.Configuration, directory.Targets);
  assert.ok(available(edit.Catalog.Items, draft));
  await assign(api, assignment);
  await assert.rejects(
    assign(
      {
        request: async () => ({
          ...assignment,
          NodeId: 'other',
          Configuration: { ...assignment.Configuration, Revision: 4 },
        }),
      },
      assignment,
    ),
  );
  await removeScreen(api, assignment.Configuration);
  await forgetRecord(api, device.Id);
  assert.equal(routes.length, 8);
});

test('a missing screen source never selects another node, mode or input on the next save', async () => {
  const { initialPicture, pictureChoices } = await import('../src/features/devices/screenDirectory.ts');
  const saved = { DeviceId: 'workstation', NodeId: 'north', Configuration: draft };
  const north = pictureChoices({ Id: 'north' }, items, saved);
  const south = pictureChoices({ Id: 'south' }, items, saved);
  assert.equal(initialPicture([...south, ...north], saved), north[0]);
  assert.equal(initialPicture(south, saved), undefined);
  assert.equal(initialPicture([...north, ...south]), undefined);
  assert.equal(initialPicture(south, undefined, draft), undefined);
  assert.equal(initialPicture(south), south[0]);
  assert.equal(
    initialPicture(north, {
      ...saved,
      Configuration: { ...draft, Source: { ...draft.Source, Settings: { Rate: 'gone' } } },
    }),
    undefined,
  );
  const active = { ...items[2], Capabilities: ['Keyboard'] };
  assert.deepEqual(pictureChoices({ Id: 'south' }, [items[0], active], saved), []);
  assert.equal(
    initialPicture(pictureChoices({ Id: 'north' }, [items[0], items[1], items[3]], saved), saved),
    undefined,
  );
});

test('a module belongs to one computer, and its replies are for the input that was asked about', async () => {
  const { moduleChoices, assignInput, removeInput, inputState, calibrate } =
    await import('../src/features/devices/screenDirectory.ts');
  const module = (Endpoint) => ({
    ...offer('Input', 'Module', Endpoint),
    Capabilities: [{ Name: 'AbsoluteRange', Value: '4095' }],
  });
  const offers = [offer('Input', 'ReadOnly', 'none'), module('one'), module('two')];
  const input = {
    DeviceId: 'desk',
    NodeId: 'peer',
    Revision: 2,
    Input: { Driver: 'Module', Endpoint: 'one', Settings: {} },
  };
  const found = (node, computer) =>
    moduleChoices({ Id: node }, offers, [input], computer).map((choice) => choice.module.Endpoint);
  assert.deepEqual(found('peer', 'desk'), ['one', 'two']);
  assert.deepEqual(found('peer', 'other'), ['two']);
  assert.deepEqual(found('elsewhere', 'other'), ['one', 'two']);

  const sent = [];
  const api = (answer) => ({
    async request(route, body, _query, policy) {
      sent.push([route.operation, body, policy?.wait]);
      return answer;
    },
  });
  await assignInput(api({ ...input, Revision: 3 }), input);
  await assert.rejects(assignInput(api({ ...input, NodeId: 'other', Revision: 3 }), input));
  await assert.rejects(assignInput(api(input), input));
  const ref = { DeviceId: 'desk', Revision: 2 };
  await removeInput(api(ref), input);
  const state = { State: 'Ready', Indicators: ['NumLock'] };
  assert.deepEqual(await inputState(api(state), input), state);
  await assert.rejects(inputState(api({ State: 'Ready' }), input));
  const targets = { Devices: [], Pending: [], Targets: [], Inputs: [input] };
  assert.deepEqual(await calibrate(api(targets), input), targets);
  assert.deepEqual(sent.at(-1), ['CalibrateScreens', ref, 55_000]);
});

test('a module behind an unknown serial bridge is listed, never picked by itself', async () => {
  const { recognized } = await import('../src/features/devices/screenDirectory.ts');
  assert.ok(recognized({ module: { Title: 'CH9329' } }));
  assert.ok(!recognized({ module: { Title: 'CH9329 · USB UART' } }));
});
test('a computer offers its own screens and input first, and to nobody else', async () => {
  const { grouped, moduleChoices } = await import('../src/features/devices/screenDirectory.ts');
  const offer = (Driver, Name) => ({
    Role: 'Input',
    Driver,
    Endpoint: 'one',
    Title: Driver,
    Capabilities: [{ Name, Value: 'true' }],
    Parameters: [],
  });
  const offers = [offer('CH9329', 'Buttons'), offer('SystemInput', 'SystemDesktop')];
  const list = (computer) => ['desk', 'node'].flatMap((Id) => moduleChoices({ Id, Name: Id }, offers, [], computer));
  const seen = (computer, choices = list(computer)) =>
    grouped(choices, (item) => item.module, computer).map(({ node, items }) => [
      node?.Id,
      items.map((item) => item.node.Id + ' ' + item.module.Driver),
    ]);
  assert.deepEqual(
    seen('desk').map(([group]) => group),
    [undefined, 'desk', 'node'],
  );
  assert.deepEqual(seen('desk')[0][1], ['desk SystemInput']);
  assert.deepEqual(seen('other', list('desk')), [
    ['desk', ['desk CH9329']],
    ['node', ['node CH9329']],
  ]);
});
