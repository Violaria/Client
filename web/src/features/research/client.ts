import type { ResearchCapabilities } from '@armillary/protocol';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { Failure, validate } from '../../protocol.ts';
export async function capabilities(api: Api): Promise<ResearchCapabilities> {
  if (!supports(api, 'researchProviders'))
    throw new Failure('research.unsupported', 'Host does not provide research discovery');
  const value = await api.request(route('researchCapabilities'));
  validate('ResearchCapabilities', value);
  return value as ResearchCapabilities;
}
