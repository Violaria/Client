import type { StageSettings, StageSettingsUpdate } from '@armillary/protocol';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { route } from '../../routes.ts';
import { Failure, validate } from '../../protocol.ts';
import type { Draft } from './cast.ts';

type Host = Pick<Api, 'features' | 'request'>;

/** The stage settings the Host keeps. */
export async function settings(api: Host): Promise<StageSettings> {
  if (!supports(api, 'StageSettings')) throw new Failure('Stage.Unsupported', 'Host does not keep stage settings');
  const value = await api.request(route('StageSettings'));
  validate('StageSettings', value);
  return value as StageSettings;
}

/**
 * Stores `draft` as the version after `version`. When the Host holds another version by then, nothing is stored and
 * the answer is the settings the Host has, marked as a conflict.
 */
export async function publish(
  api: Host,
  version: number,
  draft: Draft,
): Promise<{ stored: StageSettings; conflict: boolean }> {
  if (!supports(api, 'StageSettings')) throw new Failure('Stage.Unsupported', 'Host does not keep stage settings');
  const update: StageSettingsUpdate = {
    ExpectedVersion: version,
    Without: [...draft.Without],
    MaxObjects: draft.MaxObjects,
    EmptyPercent: draft.EmptyPercent,
  };
  validate('StageSettingsUpdate', update);
  try {
    const value = await api.request(route('PublishStageSettings'), update);
    validate('StageSettings', value);
    return { stored: value as StageSettings, conflict: false };
  } catch (error) {
    if (!(error instanceof Failure) || error.code !== 'Stage.Conflict') throw error;
    return { stored: await settings(api), conflict: true };
  }
}
