import type { PromptDefinition, SessionSnapshot, VersionRef } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { Failure, validate } from '../../protocol.ts';
import { route } from '../../routes.ts';

export async function readRunSnapshot(api: Api, runId: string): Promise<SessionSnapshot> {
  const value = await api.request(route('RunSnapshot', { RunId: runId }));
  validate('SessionSnapshot', value);
  return value as SessionSnapshot;
}

/** One stored revision of a prompt, such as the revision a Session snapshot froze. */
export async function readPrompt(api: Api, reference: VersionRef): Promise<PromptDefinition> {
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
