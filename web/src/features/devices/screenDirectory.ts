import type {
  DeviceView,
  ScreenComponent,
  ScreenOffering,
  ScreenConfiguration,
  ScreenScan,
  ScreenDirectory,
  ScreenCatalog,
  ScreenAssignment,
  ScreenTargets,
  ScreenDevice,
  ScreenInput,
  ScreenInputOrder,
  ScreenInputRef,
  ScreenInputState,
} from '@armillary/protocol';
import { supports, type Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { validate } from '../../protocol.ts';

export const partId = (part: Pick<ScreenComponent, 'Driver' | 'Endpoint'>) =>
  JSON.stringify([part.Driver, part.Endpoint]);

export function component(item: ScreenOffering): ScreenComponent {
  return {
    Driver: item.Driver,
    Endpoint: item.Endpoint,
    Settings: Object.fromEntries(item.Parameters.map((p) => [p.Name, p.Default])),
  };
}

export function available(items: ScreenOffering[], draft: ScreenConfiguration) {
  function matches(role: ScreenOffering['Role'], part: ScreenComponent) {
    const item = items.find((i) => i.Role === role && partId(i) === partId(part));
    return (
      !!item &&
      Object.entries(part.Settings).every(([name, value]) =>
        item.Parameters.some((p) => p.Name === name && (!p.Choices.length || p.Choices.includes(value))),
      )
    );
  }
  return (
    matches('Source', draft.Source) && matches('Input', draft.Input) && draft.Extras.every((x) => matches('Extra', x))
  );
}

/** What a computer shows or takes by itself, without hardware beside it. It serves that computer alone. */
export const builtIn = (item: ScreenOffering) =>
  item.Capabilities.some(({ Name }) => Name === 'DesktopArea' || Name === 'SystemDesktop');
/** The choices of one computer: what it offers itself, then the hardware each device holds. */
export function grouped<Item extends { node: DeviceView }>(
  list: Item[],
  offer: (item: Item) => ScreenOffering,
  computer: string,
) {
  const usable = list.filter((item) => !builtIn(offer(item)) || item.node.Id === computer);
  const own = usable.filter((item) => builtIn(offer(item)));
  const nodes = [...new Set(usable.map((item) => item.node))];
  const groups = [
    { node: undefined, items: own },
    ...nodes.map((node) => ({ node, items: usable.filter((item) => item.node === node && !own.includes(item)) })),
  ];
  return groups.filter((group) => group.items.length > 0);
}

/** A picture source one paired device offers, with the input it is combined with there. */
export interface Choice {
  node: DeviceView;
  source: ScreenOffering;
  input: ScreenOffering;
  extras: ScreenOffering[];
}

export function pictureChoices(node: DeviceView, items: ScreenOffering[], current?: ScreenAssignment): Choice[] {
  const saved = current?.NodeId === node.Id ? current.Configuration.Input : undefined;
  const inputs = items.filter((item) => item.Role === 'Input');
  const input =
    (saved && inputs.find((item) => partId(item) === partId(saved))) ||
    inputs.find((item) => !item.Capabilities.length);
  // Adding a picture must never silently enable an input device.
  if (!input) return [];
  const extras = items.filter((item) => item.Role === 'Extra');
  return items.filter((item) => item.Role === 'Source').map((source) => ({ node, source, input, extras }));
}

export function initialPicture(list: Choice[], current?: ScreenAssignment, pending?: ScreenConfiguration) {
  if (!current) return !pending && list.length === 1 ? list[0] : undefined;
  return list.find(
    ({ node, source, input, extras }) =>
      node.Id === current.NodeId && available([source, input, ...extras], current.Configuration),
  );
}

export async function readScreen(api: Api, scan: ScreenScan): Promise<ScreenDirectory> {
  const data = await api.request(route('ScanScreens'), scan);
  validate('ScreenDirectory', data);
  const response = data as ScreenDirectory;
  const current = response.Configuration;
  if (current && (current.TargetId !== scan.TargetId || current.BindingRevision !== scan.BindingRevision))
    throw new Error();
  return response;
}

export async function saveScreen(api: Api, draft: ScreenConfiguration) {
  validate('ScreenConfiguration', draft);
  const data = await api.request(route('ConfigureScreen'), draft);
  validate('ScreenConfiguration', data);
  const saved = data as ScreenConfiguration;
  if (
    saved.TargetId !== draft.TargetId ||
    saved.BindingRevision !== draft.BindingRevision ||
    saved.Revision !== draft.Revision + 1
  )
    throw new Error();
  return saved;
}

/** Whether the signed-in principal manages the screens of computers. */
export const screensManaged = (api: Api) =>
  api.holds('Devices:Join') && api.holds('Phones:Read') && api.holds('Phones:Manage') && supports(api, 'DeviceScreens');
export async function targets(api: Api) {
  const data = await api.request(route('ListScreenTargets'));
  validate('ScreenTargets', data);
  return data as ScreenTargets;
}
export async function discover(
  api: Api,
  DeviceId: string,
  configuration: ScreenConfiguration | undefined,
  assigned: ScreenAssignment[],
): Promise<ScreenDirectory> {
  const data = await api.request(route('DiscoverScreens'), { DeviceId });
  validate('ScreenCatalog', data);
  const taken = new Set(
    assigned
      .filter((item) => item.NodeId === DeviceId && item.Configuration.TargetId !== configuration?.TargetId)
      .map((item) => partId(item.Configuration.Source)),
  );
  const Items = (data as ScreenCatalog).Items.filter((item) => item.Role !== 'Source' || !taken.has(partId(item)));
  return { Catalog: { Items }, ...(configuration ? { Configuration: configuration } : {}) };
}
export async function assign(api: Api, assignment: ScreenAssignment) {
  validate('ScreenAssignment', assignment);
  const data = await api.request(route('AssignScreen'), assignment);
  validate('ScreenAssignment', data);
  const saved = data as ScreenAssignment;
  if (
    saved.DeviceId !== assignment.DeviceId ||
    saved.NodeId !== assignment.NodeId ||
    (assignment.Configuration.Revision > 0 && saved.Configuration.TargetId !== assignment.Configuration.TargetId) ||
    saved.Configuration.BindingRevision !== assignment.Configuration.BindingRevision ||
    saved.Configuration.Revision !== assignment.Configuration.Revision + 1
  )
    throw new Error();
}
export async function removeScreen(api: Api, { TargetId, Revision, BindingRevision }: ScreenConfiguration) {
  validate('ScreenRead', await api.request(route('RemoveScreen'), { TargetId, Revision, BindingRevision }));
}
export async function register(api: Api, Name: string) {
  const data = await api.request(route('RegisterScreenDevice'), { Name });
  validate('ScreenDevice', data);
  return data as ScreenDevice;
}
export async function forgetRecord(api: Api, DeviceId: string) {
  validate('ScreenDeviceRef', await api.request(route('ForgetScreenDevice'), { DeviceId }));
}

/** A keyboard and mouse module one paired device offers. */
export interface ModuleChoice {
  node: DeviceView;
  module: ScreenOffering;
}

/** The modules no other computer uses. An input without capabilities is the watch-only entry. */
export function moduleChoices(node: DeviceView, items: ScreenOffering[], inputs: ScreenInput[], computer: string) {
  const taken = new Set(
    inputs.filter((item) => item.NodeId === node.Id && item.DeviceId !== computer).map((item) => partId(item.Input)),
  );
  return items
    .filter((item) => item.Role === 'Input' && item.Capabilities.length > 0 && !taken.has(partId(item)))
    .filter((item) => !builtIn(item) || node.Id === computer)
    .map((module): ModuleChoice => ({ node, module }));
}
/** A module on another maker's serial bridge names it in the title and is for a person to pick. */
export const recognized = ({ module }: ModuleChoice) => !module.Title.includes(' · ');
const inputRef = ({ DeviceId, Revision }: ScreenInput): ScreenInputRef => ({ DeviceId, Revision });
export async function assignInput(api: Api, input: ScreenInput) {
  validate('ScreenInput', input);
  const data = await api.request(route('AssignScreenInput'), input);
  validate('ScreenInput', data);
  const saved = data as ScreenInput;
  if (saved.DeviceId !== input.DeviceId || saved.NodeId !== input.NodeId || saved.Revision !== input.Revision + 1)
    throw new Error();
}
export async function removeInput(api: Api, input: ScreenInput) {
  validate('ScreenInputRef', await api.request(route('RemoveScreenInput'), inputRef(input)));
}
export async function inputState(api: Api, input: ScreenInput) {
  const data = await api.request(route('ReadScreenInput'), inputRef(input));
  validate('ScreenInputState', data);
  return data as ScreenInputState;
}
export async function orderInput(api: Api, input: ScreenInput, Order: ScreenInputOrder) {
  const data = await api.request(route('ControlScreenInput'), { Target: inputRef(input), Order });
  validate('ScreenInputState', data);
  return data as ScreenInputState;
}
export async function calibrate(api: Api, input: ScreenInput) {
  // The Host ends a measurement after 50 seconds.
  const data = await api.request(route('CalibrateScreens'), inputRef(input), {}, { wait: 55_000 });
  validate('ScreenTargets', data);
  return data as ScreenTargets;
}
