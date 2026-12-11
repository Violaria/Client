import type { ConfigRef, PromptDefinition, SessionSnapshot } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { Failure, validate } from '../../protocol.ts';
import { route } from '../../routes.ts';

export async function readRunSnapshot(api: Api, runId: string): Promise<SessionSnapshot> {
  const value = await api.request(route('RunSnapshot', { RunId: runId }));
  validate('SessionSnapshot', value);
  return value as SessionSnapshot;
}

/** The prompt a Session snapshot names; the snapshot holds the revision it resolved to. */
export async function readPrompt(api: Api, reference: ConfigRef): Promise<PromptDefinition> {
  if (reference.Revision === undefined) throw new Failure('Protocol.Identity', 'A frozen reference names its revision');
  const value = await api.request(
    route('GetConfig', { Kind: 'Prompts', ConfigId: reference.Id, Revision: String(reference.Revision) }),
  );
  validate('PromptDefinition', value);
  const prompt = value as PromptDefinition;
  if (prompt.Id !== reference.Id || prompt.Revision !== reference.Revision) {
    throw new Failure('Protocol.Identity', 'Published prompt does not match its reference');
  }
  return prompt;
}
