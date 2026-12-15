import type { Translate } from '../../l10n.ts';
import { Icon } from '../../app/Menu.tsx';
import { Select } from '../../app/Select.tsx';
import { Fields, newest, type Context } from '../configuration/Fields.tsx';
import { naturalOrder } from '../configuration/roster.ts';
import { object, type Data } from '../configuration/editor.ts';
import type { Schema } from '../configuration/schema.ts';

type Candidate = {
  Id: string;
  Target: { Kind: 'Model'; Reference: { Id: string } };
  Priority: number;
  Weight: number;
};

const strategies = {
  Priority: 'gatewayStrategyPriority',
  RoundRobin: 'gatewayStrategyRoundRobin',
  Weighted: 'gatewayStrategyWeighted',
} as const;

/**
 * A route that sends its calls to connected models: the models in the order they are tried, how one is chosen when
 * there are several, its policy, and its requirements folded below.
 */
export function RouteFields({ context, root, t }: { context: Context; root: Schema; t: Translate }) {
  const body = context.body;
  const candidates = (Array.isArray(body.Candidates) ? body.Candidates : [])
    .filter((c): c is Candidate => object(c))
    .sort((a, b) => a.Priority - b.Priority || a.Id.localeCompare(b.Id));
  const bindings = newest(context.catalog.configs.Bindings ?? []).sort((a, b) =>
    naturalOrder(String(a.Id), String(b.Id)),
  );
  const strategy = String(body.Strategy ?? 'Priority');
  // The order of the rows is the order the models are tried.
  const write = (next: Candidate[]) =>
    context.set(
      ['Candidates'],
      next.map((c, i) => ({ ...c, Priority: i })),
    );
  const candidateId = (name: string) => {
    let id = name;
    for (let i = 2; candidates.some((c) => c.Id === id); i++) id = name.slice(0, 120) + '-' + i;
    return id;
  };
  const model = (binding: Data, weight = 1): Candidate => ({
    Id: candidateId(String(binding.Id)),
    Target: { Kind: 'Model', Reference: { Id: String(binding.Id) } },
    Priority: 0,
    Weight: weight,
  });
  const unused = bindings.filter((b) => !candidates.some((c) => c.Target.Reference.Id === b.Id));
  return (
    <>
      <Fields
        context={context}
        schema={{ $ref: '#/$defs/GatewayRoute' }}
        root={root}
        omit={['Id', 'Aliases', 'Policy', 'Candidates', 'Strategy', 'Requirements']}
      />
      <div className="config-field route-models">
        <span className="route-models-title">{t('gatewayRouteModels')}</span>
        <ol>
          {candidates.map((c, i) => (
            <li key={c.Id}>
              <span className="route-model-rank">{i === 0 ? t('gatewayRoutePrimary') : t('gatewayRouteFallback')}</span>
              <Select
                value={c.Target.Reference.Id}
                aria-label={t('gatewayFieldReference')}
                onChange={(event) => {
                  const binding = bindings.find((b) => b.Id === event.target.value);
                  if (binding)
                    context.set(
                      [
                        'Candidates',
                        (body.Candidates as Candidate[]).findIndex((row) => row.Id === c.Id),
                        'Target',
                        'Reference',
                        'Id',
                      ],
                      binding.Id,
                    );
                }}
              >
                {[
                  ...candidates.filter((x) => x === c).map((x) => x.Target.Reference.Id),
                  ...unused.map((b) => String(b.Id)),
                ].map((id) => (
                  <option key={id} value={id}>
                    {id}
                  </option>
                ))}
              </Select>
              {strategy === 'Weighted' && candidates.length > 1 && (
                <input
                  type="number"
                  min={1}
                  max={1000000}
                  value={c.Weight}
                  aria-label={t('gatewayFieldWeight')}
                  title={t('gatewayFieldWeight')}
                  onChange={(event) =>
                    write(
                      candidates.map((x, j) =>
                        j === i ? { ...x, Weight: Math.max(1, Number(event.target.value) || 1) } : x,
                      ),
                    )
                  }
                />
              )}
              {i > 0 && (
                <button
                  type="button"
                  className="icon-button"
                  title={t('gatewayRouteEarlier')}
                  aria-label={t('gatewayRouteEarlier')}
                  onClick={() =>
                    write(candidates.filter((_, j) => j < i - 1 || j > i).toSpliced(i - 1, 0, c, candidates[i - 1]!))
                  }
                >
                  <Icon name="send" />
                </button>
              )}
              {candidates.length > 1 && (
                <button
                  type="button"
                  className="icon-button"
                  title={t('gatewayRouteRemove')}
                  aria-label={t('gatewayRouteRemove')}
                  onClick={() => write(candidates.filter((_, j) => j !== i))}
                >
                  <Icon name="close" />
                </button>
              )}
            </li>
          ))}
        </ol>
        {unused.length > 0 && (
          <button
            type="button"
            className="quiet route-model-add"
            onClick={() => write([...candidates, model(unused[0]!)])}
          >
            <Icon name="plus" />
            {t('gatewayRouteAddFallback')}
          </button>
        )}
      </div>
      {candidates.length > 1 && (
        <label className="config-field">
          {t('gatewayFieldStrategy')}
          <Select value={strategy} onChange={(event) => context.set(['Strategy'], event.target.value)}>
            {Object.entries(strategies).map(([value, key]) => (
              <option key={value} value={value}>
                {t(key)}
              </option>
            ))}
          </Select>
        </label>
      )}
      <Fields
        context={context}
        schema={{ $ref: '#/$defs/GatewayRoute' }}
        root={root}
        omit={['Id', 'Enabled', 'Candidates', 'Strategy', 'Requirements']}
      />
      <details className="route-requirements">
        <summary>{t('gatewayFieldRequirements')}</summary>
        <Fields
          context={context}
          schema={{ $ref: '#/$defs/GatewayRoute' }}
          root={root}
          omit={['Id', 'Enabled', 'Aliases', 'Policy', 'Candidates', 'Strategy']}
        />
      </details>
    </>
  );
}
