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
          return { Devices: [device], Pending: [], Targets: [assignment] };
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
