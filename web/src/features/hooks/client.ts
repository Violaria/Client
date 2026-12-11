import type { HookList } from '@armillary/protocol';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { Failure, validate } from '../../protocol.ts';
export async function hooks(api: Api): Promise<HookList> {
  if (!supports(api, 'AgentHooks')) throw new Failure('Hook.Unsupported', 'Host does not support hooks');
  const value = await api.request(route('ListHooks'));
  validate('HookList', value);
  return value as HookList;
}
