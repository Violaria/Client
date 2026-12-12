import type { DeviceProgramGrant, DeviceUpdate, DeviceView, TransferList, TransferView } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { validate } from '../../protocol.ts';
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
