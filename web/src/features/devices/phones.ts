import type {
  DeviceView,
  PhoneResource,
  PhoneAction,
  PhoneState,
  PhoneView,
  RecipeDeviceGrant,
} from '@armillary/protocol';

export const phoneStates = {
  Connected: 'deviceOnline',
  Offline: 'deviceOffline',
  Busy: 'devicePhoneBusy',
  Human: 'devicePhoneHuman',
  Mismatch: 'devicePhoneMismatch',
  Unauthorized: 'devicePhoneUnauthorized',
} as const satisfies Record<PhoneState, string>;

export const phoneActions = {
  Launch: 'phoneLaunch',
  Observe: 'phoneObserve',
  Tap: 'phoneTap',
  Swipe: 'phoneSwipe',
  Key: 'phoneKey',
  Screenshot: 'phoneScreenshot',
  Input: 'phoneInput',
  OpenChat: 'phoneOpenChat',
  SendMessage: 'phoneSendMessage',
  Checkout: 'phoneCheckout',
  Bill: 'phoneBill',
} as const satisfies Record<PhoneAction, string>;

export function phoneState(device: DeviceView, phone: PhoneView) {
  return phoneStates[device.Online ? phone.State : 'Offline'];
}

// A phone-only grant must never add generic device abilities. Revocation
// remains possible after the node stops reporting a package or an action.
export function togglePhone(
  grants: RecipeDeviceGrant[],
  device: string,
  phone: string,
  pkg: string,
  action: PhoneAction,
): RecipeDeviceGrant[] {
  if (device === '*') return grants;
  const entry = grants.find((item) => item.Device === device);
  const phones = entry?.Phones ?? [];
  const applications = phones.find((item) => item.PhoneId === phone)?.Applications ?? [];
  const actions = applications.find((item) => item.Package === pkg)?.Actions ?? [];
  const next = actions.includes(action) ? actions.filter((item) => item !== action) : [...actions, action];
  const apps = applications.filter((item) => item.Package !== pkg);
  if (next.length) apps.push({ Package: pkg, Actions: next });
  const selected = phones.filter((item) => item.PhoneId !== phone);
  if (apps.length) selected.push({ PhoneId: phone, Applications: apps });
  const update: RecipeDeviceGrant = { Device: device, Abilities: entry?.Abilities ?? [] };
  if (selected.length) update.Phones = selected;
  if (!selected.length && !update.Abilities.length) return grants.filter((item) => item !== entry);
  return entry ? grants.map((item) => (item === entry ? update : item)) : [...grants, update];
}

export function directoryControl(resource: PhoneResource, enabled: boolean) {
  const { Control, Binding, Outcome, Phone } = resource;
  if (Control === 'Unknown') return;
  if (
    Control === 'Ready' &&
    (!enabled || Binding !== 'Active' || Phone.State !== 'Connected' || Outcome === 'Pending' || Outcome === 'Unknown')
  )
    return;
  return Control;
}
