import type { SandboxAction, SandboxControl, SandboxControls, SandboxList, SessionView } from '@armillary/protocol';
import { supports, type Api } from '../../api.ts';
import { validate } from '../../protocol.ts';
import { route } from '../../routes.ts';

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

/** Opens a Session of `recipe` in the guest's own folder and returns its ID. */
export async function openSandboxSession(api: Api, item: SandboxControl, recipe: string): Promise<string> {
  const value = await api.request(route('CreateSandboxSession'), {
    Selection: { Id: item.Id, Generation: item.Generation, Mode: item.Mode, WaitMilliseconds: 0 },
    Request: { Recipe: { Id: recipe }, WorkspaceId: '' },
  });
  validate('SessionView', value);
  return (value as SessionView).Id;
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
