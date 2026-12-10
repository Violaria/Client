import type { HookList } from '@armillary/protocol';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { Failure, validate } from '../../protocol.ts';
export async function hooks(api: Api): Promise<HookList> {
  if (!supports(api, 'agentHooks')) throw new Failure('hook.unsupported', 'Host does not support hooks');
  const value = await api.request(route('listHooks'));
  validate('HookList', value);
  return value as HookList;
}
