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

/** The seconds a hook of `event` may take; a check, which asks a model, may take a minute. */
export const timeLimit = (event: HookEvent, check = false): number =>
  check ? 60 : event === 'PreToolUse' ? 10 : event === 'PostToolUse' ? 60 : event === 'Stop' ? 300 : 3;

/** The `Text.Decide` bindings a check may ask, and the Recipes and branches a hook may name. */
export async function hookChoices(api: Api): Promise<{ decisions: string[]; recipes: string[] }> {
  const [bindings, families] = await Promise.all([
    listed(api, 'CapabilityBindings'),
    supports(api, 'NamedRecipeBranches') ? listed(api, 'RecipeFamilies') : [],
  ]);
  const decisions = bindings
    .filter((binding) => (binding.Capability as { Id?: string } | undefined)?.Id === 'Text.Decide')
    .map((binding) => String(binding.Id));
  const recipes = families.flatMap((family) => [
    String(family.Id),
    ...Object.keys((family.Branches as Record<string, unknown> | undefined) ?? {}).map(
      (branch) => `${String(family.Id)}@${branch}`,
    ),
  ]);
  return { decisions, recipes };
}
export const toolEvent = (event: HookEvent): boolean => event === 'PreToolUse' || event === 'PostToolUse';
