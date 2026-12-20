import type {
  PhoneCandidate,
  PhoneScanResult,
  PhoneSelection,
  PhoneDirectory,
  PhoneResource,
  PhoneClaim,
  PhoneRebind,
  PhoneRetire,
} from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { validate } from '../../protocol.ts';

export function currentTerminals(items: PhoneResource[]): PhoneResource[] {
  return items.filter((item) => item.Binding !== 'Retired');
}

export async function directory(api: Api): Promise<PhoneDirectory> {
  const data = await api.request(route('ListPhoneResources'));
  validate('PhoneDirectory', data);
  const result = data as PhoneDirectory;
  return { ...result, Items: currentTerminals(result.Items) };
}

export async function scanPhones(api: Api, device: string): Promise<PhoneScanResult> {
  const data = await api.request(route('ScanPhones'), { Device: device });
  validate('PhoneScanResult', data);
  return data as PhoneScanResult;
}

export async function registerPhone(api: Api, request: PhoneSelection): Promise<PhoneCandidate> {
  validate('PhoneSelection', request);
  const data = await api.request(route('RegisterPhone'), request);
  validate('PhoneCandidate', data);
  const candidate = data as PhoneCandidate;
  if (candidate.Device !== request.Device || candidate.Name !== request.Name || candidate.Applications.length)
    throw new Error();
  return candidate;
}

export type Change =
  | { op: 'ClaimPhone'; body: PhoneClaim }
  | { op: 'RebindPhone'; id: string; body: PhoneRebind }
  | { op: 'RetirePhone'; id: string; body: PhoneRetire };

export async function change(api: Api, c: Change): Promise<PhoneResource> {
  const path = c.op === 'ClaimPhone' ? route(c.op) : route(c.op, { PhoneId: c.id });
  const data = await api.request(path, c.body);
  validate('PhoneResource', data);
  return data as PhoneResource;
}
