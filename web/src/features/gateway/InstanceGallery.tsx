import { useEffect, useState } from 'react';
import type { GatewayHealthView, GatewayInstanceStatus, ResourceGroupObservation } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Icon } from '../../app/Menu.tsx';
import { object, type Data } from '../configuration/editor.ts';
import { instanceName } from '../configuration/instanceName.ts';
import { naturalOrder } from '../configuration/roster.ts';
import { readHostHealth } from '../hosts/client.ts';
import { send } from './client.ts';
import { problems, reach, reachKeys, type Reach } from './health.ts';

/** Names shown on a card before the rest are counted. */
const SHOWN = 4;

/** Every backend instance at a glance: whether it can be reached, what it serves, and how busy its resources are. */
export function InstanceGallery({
  api,
  t,
  instances,
  bindings,
  choose,
  create,
}: {
  api: Api;
  t: Translate;
  /** The newest revision of each instance. */
  instances: Data[];
  /** The newest revision of each binding, of either kind. */
  bindings: Data[];
  choose: (instance: Data) => void;
  create: () => void;
}) {
  const [states, setStates] = useState<Record<string, Reach>>({});
  const [groups, setGroups] = useState<ResourceGroupObservation[]>([]);
  const key = instances.map((item) => `${item.Id}:${item.Revision}`).join(',');
  useEffect(() => {
    const controller = new AbortController();
    for (const item of instances) {
      const input = { Instance: { Id: String(item.Id), Revision: Number(item.Revision) } };
      void Promise.all([
        send<GatewayInstanceStatus>(api, { operation: 'Instances/Status', input }, controller.signal),
        send<GatewayHealthView>(api, { operation: 'Health/Read', input }, controller.signal),
      ]).then(
        ([status, health]) =>
          !controller.signal.aborted &&
          setStates((was) => ({ ...was, [String(item.Id)]: reach(problems(status, t).length > 0, health) })),
        () => undefined,
      );
    }
    void readHostHealth(api).then(
      (health) => !controller.signal.aborted && setGroups(health.ResourceGroups ?? []),
      () => undefined,
    );
    return () => {
      controller.abort();
    };
  }, [api, key]);
  return (
    <div className="model-gallery instance-gallery">
      {instances.map((item) => {
        const { label, badge } = instanceName(item);
        const state = states[String(item.Id)];
        const group = groups.find((entry) => entry.Name === item.ResourceGroup);
        const serves = bindings
          .filter((binding) => object(binding.Instance) && binding.Instance.Id === item.Id)
          .map((binding) => String(binding.Id))
          .sort(naturalOrder);
        return (
          <button key={String(item.Id)} type="button" className="model-card" onClick={() => choose(item)}>
            <span className="instance-card-head">
              <span className="mcp-mark" aria-hidden="true">
                {(badge ?? label).charAt(0).toUpperCase()}
              </span>
              <span>
                <strong>{label}</strong>
                <small>{badge}</small>
              </span>
              {state && (
                <span
                  className={`connection-dot ${state}`}
                  role="img"
                  aria-label={t(reachKeys[state])}
                  title={t(reachKeys[state])}
                />
              )}
            </span>
            <span className="model-tags">
              {serves.slice(0, SHOWN).map((name) => (
                <span key={name}>{name}</span>
              ))}
              {serves.length > SHOWN && <span title={serves.slice(SHOWN).join('\n')}>+{serves.length - SHOWN}</span>}
            </span>
            <span className="instance-card-foot" title={t('fieldResourceGroup')}>
              <span>{String(item.ResourceGroup ?? '')}</span>
              {group && (
                <span className="capacity" aria-label={`${group.Capacity - group.Available} / ${group.Capacity}`}>
                  {Array.from({ length: Math.min(group.Capacity, 12) }, (_, i) => (
                    <i key={i} data-used={i < group.Capacity - group.Available || undefined} />
                  ))}
                </span>
              )}
            </span>
          </button>
        );
      })}
      <button type="button" className="model-card off new" onClick={create}>
        <Icon name="plus" />
        {t('instanceNew')}
      </button>
    </div>
  );
}
