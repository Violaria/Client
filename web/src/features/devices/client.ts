import type {
  DeviceWorkEnded,
  DeviceConnections,
  DevicePairingIssued,
  DevicePairingIssue,
  DevicePairingRevoked,
  DeviceProgramGrant,
  DeviceUpdate,
  DeviceView,
  PhoneHandoffView,
  PhoneScreenFrame,
  ScreenPicture,
  ScreenTime,
  ScreenTimeUpdate,
  PhoneHandoffRequest,
  Folder,
  FolderMode,
  FolderModeChange,
  TransferList,
  TransferView,
} from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { Failure, validate } from '../../protocol.ts';
import { route } from '../../routes.ts';

/** Gives device `id` another name, another icon or both; answers the device as the Host now holds it. */
export async function updateDevice(api: Api, id: string, change: DeviceUpdate): Promise<DeviceView> {
  const value = await api.request(route('UpdateDevice', { DeviceId: id }), change);
  validate('DeviceView', value);
  return value as DeviceView;
}

/** How long voice and device work lasted, with the allowances set for them. */
export async function readScreenTime(api: Api): Promise<ScreenTime> {
  const value = await api.request(route('ScreenTime'));
  validate('ScreenTime', value);
  return value as ScreenTime;
}

/** Sets the allowances; answers them as the Host now holds them. */
export async function publishScreenTime(api: Api, update: ScreenTimeUpdate): Promise<ScreenTime> {
  const value = await api.request(route('PublishScreenTime'), update);
  validate('ScreenTime', value);
  return value as ScreenTime;
}

/** Revokes the credential of device `id`; answers the device as the Host now holds it. */
export async function revokeDevice(api: Api, id: string): Promise<DeviceView> {
  const value = await api.request(route('RevokeDevice', { DeviceId: id }));
  validate('DeviceView', value);
  return value as DeviceView;
}

/** Names the programs of device `id` that Sessions may run; answers the device as the Host now holds it. */
export async function setDevicePrograms(api: Api, id: string, allowed: DeviceProgramGrant[]): Promise<DeviceView> {
  const value = await api.request(route('SetDevicePrograms', { DeviceId: id }), { Allowed: allowed });
  validate('DeviceView', value);
  return value as DeviceView;
}

/** The transfers between the devices of the signed-in principal, newest first. */
export async function listTransfers(api: Api): Promise<TransferView[]> {
  const value = await api.request(route('ListTransfers'));
  validate('TransferList', value);
  return (value as TransferList).Items;
}

/** Forgets device `id` with its folders. */
export async function deleteDevice(api: Api, id: string): Promise<void> {
  await api.request(route('DeleteDevice', { DeviceId: id }));
}

/** Unmounts folder `folder` of device `device`; its Sessions are away until it is mounted again. */
export async function unmountFolder(api: Api, device: string, folder: string): Promise<void> {
  await api.request(route('UnmountFolder', { DeviceId: device, FolderId: folder }));
}

/** Mounts an unmounted folder again; its Sessions return. */
export async function mountFolder(api: Api, device: string, folder: string): Promise<Folder> {
  const value = await api.request(route('MountFolder', { DeviceId: device, FolderId: folder }));
  validate('Folder', value);
  return value as Folder;
}

/** Mounts a folder read-only or read-write on the Host's side; the device's own mode still applies. */
export async function setFolderMode(api: Api, device: string, folder: string, mode: FolderMode): Promise<Folder> {
  const body: FolderModeChange = { Mode: mode };
  validate('FolderModeChange', body);
  const value = await api.request(route('SetFolderMode', { DeviceId: device, FolderId: folder }), body);
  validate('Folder', value);
  return value as Folder;
}

/** Gives a folder a name, or takes it away with an empty one. */
export async function renameFolder(api: Api, device: string, folder: string, name: string): Promise<Folder> {
  const body = name.trim() ? { Name: name.trim() } : {};
  const value = await api.request(route('NameFolder', { DeviceId: device, FolderId: folder }), body);
  validate('Folder', value);
  return value as Folder;
}

/** A grant stays in the open dialog. Never expose its secret to a URL or failure report. */
export async function issuePairing(api: Api, rejoin?: string): Promise<DevicePairingIssued> {
  const target: DevicePairingIssue = rejoin ? { Purpose: 'Rejoin', Rejoin: rejoin } : { Purpose: 'New' };
  validate('DevicePairingIssue', target);
  const value = await api.request(route('IssueDevicePairing'), target);
  validate('DevicePairingIssued', value);
  const grant = value as DevicePairingIssued;
  if (
    grant.Target.Purpose !== target.Purpose ||
    grant.Target.Rejoin !== target.Rejoin ||
    grant.Credential.split('_')[2] !== grant.PairingId
  )
    throw new Failure('Protocol.Invalid', 'Unexpected pairing response');
  return grant;
}

export async function revokePairing(api: Api, id: string): Promise<void> {
  validate('DevicePairingRevoked', { PairingId: id });
  const value = await api.request(route('RevokeDevicePairing', { PairingId: id }));
  validate('DevicePairingRevoked', value);
  if ((value as DevicePairingRevoked).PairingId !== id)
    throw new Failure('Protocol.Invalid', 'Unexpected pairing response');
}

export async function connections(api: Api): Promise<DeviceConnections> {
  const value = await api.request(route('ListDeviceConnections'));
  validate('DeviceConnections', value);
  return value as DeviceConnections;
}

export async function handoff(api: Api, request: PhoneHandoffRequest): Promise<PhoneHandoffView> {
  const value = await api.request(route('ControlPhone', { PhoneId: request.PhoneId }), request);
  validate('PhoneHandoffView', value);
  const result = value as PhoneHandoffView;
  if (result.PhoneId !== request.PhoneId) throw new Failure('Protocol.Invalid', 'Mismatched terminal');
  return result;
}

// A new connection invalidates the preceding epoch. Recover only by reading,
// even when the previous operation was interrupted after dispatch.
export async function inspectControl(api: Api, PhoneId: string, signal: AbortSignal) {
  for (const delay of [0, 300, 850, 1800]) {
    if (delay) await new Promise((resolve) => setTimeout(resolve, delay));
    signal.throwIfAborted();
    try {
      return await handoff(api, { PhoneId, Operation: 'Inspect' });
    } catch (error) {
      if (error instanceof Failure && (error.code.startsWith('Auth.') || error.code === 'Phone.Denied')) throw error;
    }
  }
  throw new Failure('Connection.Failed', 'Control status unavailable');
}

// A single user action can require two requests. Only inspection may be retried.
export async function requestControl(
  api: Api,
  PhoneId: string,
  action: PhoneHandoffRequest['Operation'] | 'Resume',
  signal: AbortSignal,
  dispatch: () => void,
  current?: PhoneHandoffView,
): Promise<PhoneHandoffView> {
  if (action === 'Stop') {
    // Repeating inspection could select a later input. Inspect once, bind to
    // that action only and never retry a stop after an ambiguous reply.
    signal.throwIfAborted();
    const view = await handoff(api, { PhoneId, Operation: 'Inspect' });
    signal.throwIfAborted();
    if (view.State !== 'Busy' || !view.ActionVersion) return view;
    dispatch();
    return handoff(api, { PhoneId, Operation: 'Stop', Version: view.ActionVersion });
  }
  const view = action === 'Return' && current ? current : await inspectControl(api, PhoneId, signal);
  signal.throwIfAborted();
  const ready = view.State === 'Ready' || view.State === 'Busy';
  if (
    action === 'Inspect' ||
    (action === 'Takeover' && !ready && view.State !== 'Paused') ||
    (action === 'Pause' && !ready) ||
    (action === 'Resume' && view.State !== 'Paused') ||
    (action === 'Return' && (!current || view.State !== 'Human' || view.PhoneId !== PhoneId))
  )
    return view;
  dispatch();
  try {
    return await handoff(api, { PhoneId, Operation: action === 'Resume' ? 'Return' : action, Version: view.Version });
  } catch {
    return inspectControl(api, PhoneId, signal);
  }
}

export async function readScreen(api: Api, PhoneId: string, revision: number, signal: AbortSignal) {
  const value = await api.request(route('ReadPhoneScreen', { PhoneId }), undefined, {}, { bytes: 700000, signal });
  validate('PhoneScreenFrame', value);
  const frame = value as PhoneScreenFrame;
  if (frame.BindingRevision !== revision) throw new Failure('Phone.Stale', 'Screen binding changed');
  return 'data:image/jpeg;base64,' + frame.Jpeg;
}

export async function displayFrame(
  api: Api,
  TargetId: string,
  BindingRevision: number,
  Revision: number,
  signal: AbortSignal,
) {
  const data = await api.request(
    route('ReadScreenFrame'),
    { TargetId, BindingRevision, Revision },
    {},
    { bytes: 710000, signal },
  );
  validate('ScreenPicture', data);
  return 'data:image/jpeg;base64,' + (data as ScreenPicture).Jpeg;
}

/** Ends the runs that use a phone or a computer, and the voice of their Sessions. Says whether there was one. */
export async function endWork(api: Api, id: string): Promise<boolean> {
  const ended = (await api.request(route('EndDeviceWork', { DeviceId: id }))) as DeviceWorkEnded;
  return ended.Runs.length > 0;
}

export function watchScreen(
  api: Api,
  phoneId: string,
  revision: number,
  show: (url: string) => void,
  fail: (error: unknown) => void,
  clear: () => void = () => {},
  configuration?: number,
) {
  let attempts = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stop: () => void;
  function connect() {
    stop = pollScreen(
      api,
      phoneId,
      revision,
      (frame) => {
        attempts = 0;
        show(frame);
      },
      (error) => {
        if (error instanceof Failure && ['Phone.Offline', 'Connection.Failed'].includes(error.code) && attempts < 3) {
          clear();
          timer = setTimeout(connect, 250 * 2 ** attempts++);
        } else {
          fail(error);
        }
      },
      configuration,
    );
  }
  connect();
  return () => {
    clearTimeout(timer);
    stop();
  };
}

// Keep at most two frames in flight. A slow earlier reply must not rewind
// the picture and any failure must discard both outstanding requests.
function pollScreen(
  api: Api,
  phoneId: string,
  revision: number,
  show: (url: string) => void,
  fail: (error: unknown) => void,
  configuration?: number,
) {
  const pending = new AbortController();
  const { signal } = pending;
  const interval = configuration === undefined ? 50 : 25;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let issued = 0;
  let shown = 0;
  let outstanding = 0;
  let due = 0;
  function stop() {
    pending.abort();
    clearTimeout(timer);
  }
  function schedule() {
    if (signal.aborted || outstanding >= 2 || timer !== undefined) return;
    timer = setTimeout(next, Math.max(0, due - performance.now()));
  }
  async function next() {
    timer = undefined;
    if (signal.aborted) return;
    const sequence = ++issued;
    outstanding++;
    due = performance.now() + interval;
    schedule();
    try {
      const frame =
        configuration === undefined
          ? await readScreen(api, phoneId, revision, signal)
          : await displayFrame(api, phoneId, revision, configuration, signal);
      if (!signal.aborted && sequence > shown) {
        shown = sequence;
        show(frame);
      }
    } catch (error) {
      if (signal.aborted) return;
      stop();
      fail(error);
    } finally {
      outstanding--;
      schedule();
    }
  }
  void next();
  return stop;
}
