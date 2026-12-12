import type {
  DeviceConnections,
  DevicePairingIssued,
  DevicePairingIssue,
  DevicePairingRevoked,
  DeviceProgramGrant,
  DeviceUpdate,
  DeviceView,
  SandboxList,
  SandboxAction,
  SandboxControl,
  SandboxControls,
  TransferList,
  TransferView,
} from '@armillary/protocol';
import { supports, type Api } from '../../api.ts';
import { Failure, validate } from '../../protocol.ts';
import { route } from '../../routes.ts';

/** Gives device `id` another name, another icon or both; answers the device as the Host now holds it. */
export async function updateDevice(api: Api, id: string, change: DeviceUpdate): Promise<DeviceView> {
  const value = await api.request(route('UpdateDevice', { DeviceId: id }), change);
  validate('DeviceView', value);
  return value as DeviceView;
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

/** Forgets folder `folder` of device `device`. */
export async function deleteFolder(api: Api, device: string, folder: string): Promise<void> {
  await api.request(route('DeleteFolder', { DeviceId: device, FolderId: folder }));
}

/** Explicitly observed guests can never be used as DeviceView targets. */
export async function listSandboxes(api: Api): Promise<SandboxList['Items']> {
  if (!supports(api, 'SandboxInventory') || !api.holds('Principals:Read')) return [];
  const value = await api.request(route('ListSandboxes'));
  validate('SandboxList', value);
  return (value as SandboxList).Items;
}

export type Command =
  'RequestSandboxOperation' | 'ApproveSandboxOperation' | 'CancelSandboxOperation' | 'ReconcileSandbox';

export async function listSandboxControls(api: Api): Promise<SandboxControl[]> {
  if (!supports(api, 'SandboxControl') || !api.holds('Sandboxes:Manage')) return [];
  const value = await api.request(route('ListSandboxControls'));
  validate('SandboxControls', value);
  return (value as SandboxControls).Items;
}

export async function changeSandbox(
  api: Api,
  item: SandboxControl,
  command: Command,
  action?: SandboxAction,
): Promise<SandboxControl | undefined> {
  const input =
    command === 'ReconcileSandbox'
      ? { Generation: item.Generation }
      : command === 'RequestSandboxOperation'
        ? { Generation: item.Generation, Action: action }
        : item.Pending;
  const value = await api.request(route(command, { SandboxId: item.Id }), input);

  if (command === 'RequestSandboxOperation') {
    validate('SandboxOperation', value);
    return;
  }
  validate('SandboxControl', value);
  return value as SandboxControl;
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
