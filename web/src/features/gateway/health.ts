import type { GatewayHealthView, GatewayInstanceStatus } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';

/** Whether an instance can be reached, as its configuration and its last test tell. */
export type Reach = 'blocked' | 'untested' | 'reachable' | 'unreachable';

export const reachKeys = {
  blocked: 'gatewayConnectionBlocked',
  untested: 'gatewayConnectionUntested',
  reachable: 'gatewayConnectionOk',
  unreachable: 'gatewayConnectionFailed',
} as const satisfies Record<Reach, string>;

/** Reasons the Host cannot use the instance, from its own configuration. */
export function problems(status: GatewayInstanceStatus | null, t: Translate): string[] {
  if (!status) return [];
  return [
    !status.Implemented && t('gatewayDriverMissing'),
    !status.Enabled && t('gatewayInstanceDisabled'),
    status.Credential && !status.Credential.Ready && t('gatewayKeyMissing'),
    status.Implemented && status.Enabled && !status.Ready && !(status.Credential && !status.Credential.Ready)
      ? t('gatewayConfigInvalid')
      : false,
  ].filter((text): text is string => !!text);
}

export function reach(blocked: boolean, health: GatewayHealthView | null): Reach {
  if (blocked) return 'blocked';
  return health?.LastProbeOk === undefined ? 'untested' : health.LastProbeOk ? 'reachable' : 'unreachable';
}
