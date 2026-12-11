import type { HookDefinition, HookEvent, HookList } from '@armillary/protocol';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { Failure, validate } from '../../protocol.ts';
import type { Data } from '../configuration/editor.ts';
import { listed, publish, remove } from '../configuration/publishing.ts';

export async function hooks(api: Api): Promise<HookList> {
  if (!supports(api, 'AgentHooks')) throw new Failure('Hook.Unsupported', 'Host does not support hooks');
  const value = await api.request(route('ListHooks'));
  validate('HookList', value);
  return value as HookList;
}
/** The published hooks, those switched off included. */
export const definitions = async (api: Api) => (await listed(api, 'Hooks')) as unknown as HookDefinition[];
/** Publishes `hook` after the revision it was opened at. */
export const saveHook = (api: Api, hook: HookDefinition, current?: HookDefinition) =>
  publish(api, 'Hooks', hook as unknown as Data, current as unknown as Data | undefined);
export const deleteHook = (api: Api, hook: HookDefinition) => remove(api, 'Hooks', hook as unknown as Data);

/** The seconds a hook of `event` may take. */
export const timeLimit = (event: HookEvent): number =>
  event === 'PreToolUse' ? 10 : event === 'PostToolUse' ? 60 : event === 'Stop' ? 300 : 3;
export const toolEvent = (event: HookEvent): boolean => event === 'PreToolUse' || event === 'PostToolUse';
