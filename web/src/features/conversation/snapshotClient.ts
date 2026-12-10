import type { PromptDefinition, SessionSnapshot, VersionRef } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { Failure, validate } from '../../protocol.ts';
import { route } from '../../routes.ts';

export async function readRunSnapshot(api: Api, runId: string): Promise<SessionSnapshot> {
  const value = await api.request(route('runSnapshot', { runId }));
  validate('SessionSnapshot', value);
  return value as SessionSnapshot;
}

export async function readPrompt(api: Api, reference: VersionRef): Promise<PromptDefinition> {
  const value = await api.request(
    route('getConfig', { kind: 'prompts', configId: reference.id, revision: String(reference.revision) }),
  );
  validate('PromptDefinition', value);
  const prompt = value as PromptDefinition;
  if (prompt.id !== reference.id || prompt.revision !== reference.revision) {
    throw new Failure('protocol.identity', 'Published prompt does not match its reference');
  }
  return prompt;
}
