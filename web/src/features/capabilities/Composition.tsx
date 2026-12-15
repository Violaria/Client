import { instanceText } from '../configuration/instanceName.ts';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Fact, Fold, Group } from '../inspector/parts.tsx';
import { useCapabilities } from './useCapabilities.ts';
import { Vacant, Waiting } from '../../app/Placeholder.tsx';
export function Composition({
  api,
  session,
  t,
  report,
}: {
  api: Api;
  session: string;
  t: Translate;
  report: (error: unknown) => void;
}) {
  const c = useCapabilities(api, session, report);
  if (!c.data) return <Waiting t={t} />;
  const bindings = Object.entries(c.data.Bindings);
  if (!bindings.length) return <Vacant icon="parts" label={t('compositionEmpty')} />;
  return (
    <div className="composition-panel">
      {bindings.map(([alias, resolved]) => (
        <section className="capability-card" key={alias}>
          <Group label={alias}>
            <Fact label={t('capability')}>
              {resolved.Capability.Id}@{resolved.Capability.Revision}
            </Fact>
            <Fact label={t('capabilityBinding')}>
              {resolved.Binding.Id}@{resolved.Binding.Revision}
            </Fact>
            {resolved.Binding.Model && <Fact label={t('capabilityModel')}>{resolved.Binding.Model}</Fact>}
            <Fact label={t('capabilityDriver')}>
              <span title={`${resolved.Instance.Id}@${resolved.Instance.Revision}`}>
                {instanceText(resolved.Instance.Id, [resolved.Instance])}
              </span>
            </Fact>
          </Group>
          <Fold label={t('capabilityParameters')}>
            <pre>{JSON.stringify(resolved.Binding.Parameters, null, 2)}</pre>
          </Fold>
        </section>
      ))}
    </div>
  );
}
