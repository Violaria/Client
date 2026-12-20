import type {
  SandboxAction,
  SandboxControl,
  SandboxControls,
  SandboxList,
  SandboxOperation,
  SessionView,
} from '@armillary/protocol';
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

/** Requests an action on a sandbox; the operation waits for approval unless policy approved it. */
export async function requestSandbox(api: Api, item: SandboxControl, action: SandboxAction): Promise<SandboxOperation> {
  const value = await api.request(route('RequestSandboxOperation', { SandboxId: item.Id }), {
    Generation: item.Generation,
    Action: action,
  });
  validate('SandboxOperation', value);
  return value as SandboxOperation;
}

export async function approveSandbox(api: Api, operation: SandboxOperation): Promise<void> {
  const value = await api.request(route('ApproveSandboxOperation', { SandboxId: operation.SandboxId }), operation);
  validate('SandboxControl', value);
}

export async function cancelSandbox(api: Api, sandbox: string, operation: SandboxOperation): Promise<void> {
  const value = await api.request(route('CancelSandboxOperation', { SandboxId: sandbox }), operation);
  validate('SandboxControl', value);
}

/** Asks the guest's manager again how the last dispatched operation ended. */
export async function reconcileSandbox(api: Api, item: SandboxControl): Promise<void> {
  const value = await api.request(route('ReconcileSandbox', { SandboxId: item.Id }), { Generation: item.Generation });
  validate('SandboxControl', value);
}
