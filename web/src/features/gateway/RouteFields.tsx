import type { Translate } from '../../l10n.ts';
import { Select } from '../../app/Select.tsx';
import { Fields, newest, type Context } from '../configuration/Fields.tsx';
import { naturalOrder } from '../configuration/roster.ts';
import { object, type Data } from '../configuration/editor.ts';
import type { Schema } from '../configuration/schema.ts';

type Candidate = {
  id: string;
  target: { kind: 'model'; reference: { id: string; revision: number } };
  priority: number;
  weight: number;
};

const strategies = {
  priority: 'gatewayStrategyPriority',
  roundRobin: 'gatewayStrategyRoundRobin',
  weighted: 'gatewayStrategyWeighted',
} as const;

/**
 * A route that sends its calls to connected models: the models in the order they are tried, how one is chosen when
 * there are several, its policy, and its requirements folded below.
 */
export function RouteFields({ context, root, t }: { context: Context; root: Schema; t: Translate }) {
  const body = context.body;
  const candidates = (Array.isArray(body.candidates) ? body.candidates : [])
    .filter((c): c is Candidate => object(c))
    .sort((a, b) => a.priority - b.priority || a.id.localeCompare(b.id));
  const bindings = newest(context.catalog.configs.bindings ?? []).sort((a, b) =>
    naturalOrder(String(a.id), String(b.id)),
  );
  const strategy = String(body.strategy ?? 'priority');
  // The order of the rows is the order the models are tried.
  const write = (next: Candidate[]) =>
    context.set(
      ['candidates'],
      next.map((c, i) => ({ ...c, priority: i })),
    );
  const model = (binding: Data, weight = 1): Candidate => ({
    id: String(binding.id),
    target: { kind: 'model', reference: { id: String(binding.id), revision: Number(binding.revision) } },
    priority: 0,
    weight,
  });
  const unused = bindings.filter((b) => !candidates.some((c) => c.target.reference.id === b.id));
  return (
    <>
      <Fields
        context={context}
        schema={{ $ref: '#/$defs/GatewayRoute' }}
        root={root}
        omit={['id', 'candidates', 'strategy', 'requirements']}
      />
      <div className="config-field route-models">
        <span className="route-models-title">{t('gatewayRouteModels')}</span>
        <ol>
          {candidates.map((c, i) => (
            <li key={c.id}>
              <span className="route-model-rank">{i === 0 ? t('gatewayRoutePrimary') : t('gatewayRouteFallback')}</span>
              <Select
                value={c.target.reference.id}
                aria-label={t('gatewayFieldReference')}
                onChange={(event) => {
                  const binding = bindings.find((b) => b.id === event.target.value);
                  if (binding) write(candidates.map((x, j) => (j === i ? model(binding, x.weight) : x)));
                }}
              >
                {[
                  ...candidates.filter((x) => x === c).map((x) => x.target.reference.id),
                  ...unused.map((b) => String(b.id)),
                ].map((id) => (
                  <option key={id} value={id}>
                    {id}
                  </option>
                ))}
              </Select>
              {strategy === 'weighted' && candidates.length > 1 && (
                <input
                  type="number"
                  min={1}
                  max={1000000}
                  value={c.weight}
                  aria-label={t('gatewayFieldWeight')}
                  title={t('gatewayFieldWeight')}
                  onChange={(event) =>
                    write(
                      candidates.map((x, j) =>
                        j === i ? { ...x, weight: Math.max(1, Number(event.target.value) || 1) } : x,
                      ),
                    )
                  }
                />
              )}
              {i > 0 && (
                <button
                  type="button"
                  className="quiet"
                  onClick={() =>
                    write(candidates.filter((_, j) => j < i - 1 || j > i).toSpliced(i - 1, 0, c, candidates[i - 1]!))
                  }
                >
                  {t('gatewayRouteEarlier')}
                </button>
              )}
              {candidates.length > 1 && (
                <button
                  type="button"
                  className="quiet danger"
                  onClick={() => write(candidates.filter((_, j) => j !== i))}
                >
                  {t('gatewayRouteRemove')}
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
            {t('gatewayRouteAddFallback')}
          </button>
        )}
      </div>
      {candidates.length > 1 && (
        <label className="config-field">
          {t('gatewayFieldStrategy')}
          <Select value={strategy} onChange={(event) => context.set(['strategy'], event.target.value)}>
            {Object.entries(strategies).map(([value, key]) => (
              <option key={value} value={value}>
                {t(key)}
              </option>
            ))}
          </Select>
        </label>
      )}
      <details className="route-requirements">
        <summary>{t('gatewayFieldRequirements')}</summary>
        <Fields
          context={context}
          schema={{ $ref: '#/$defs/GatewayRoute' }}
          root={root}
          omit={['id', 'enabled', 'aliases', 'policy', 'candidates', 'strategy']}
        />
      </details>
    </>
  );
}
