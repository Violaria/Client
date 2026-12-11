import type { ModelContract } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { object, type Data } from '../configuration/editor.ts';
import { tagName } from '../configuration/roster.ts';
import type { Unrouted } from '../gateway/routing.ts';

const sizes = new Intl.NumberFormat('en', { notation: 'compact', maximumFractionDigits: 1 });
/** A count of tokens, as `131K`. */
export const tokens = (count: number) => sizes.format(count);

/** The connected models a route tries, in order. */
export function chain(route: Data | undefined): string[] {
  return (Array.isArray(route?.Candidates) ? route.Candidates : [])
    .filter(object)
    .sort((a, b) => Number(a.Priority) - Number(b.Priority))
    .flatMap((candidate) =>
      object(candidate.Target) && object(candidate.Target.Reference) ? [String(candidate.Target.Reference.Id)] : [],
    );
}

function Chain({ models }: { models: string[] }) {
  return (
    <ol className="model-chain">
      {models.map((model) => (
        <li key={model}>{model}</li>
      ))}
    </ol>
  );
}

/** Every model at a glance: what it can do, how much it reads, and the connected models its calls go to. */
export function Gallery({
  t,
  models,
  routes,
  unrouted,
  choose,
  draft,
}: {
  t: Translate;
  models: ModelContract[];
  routes: Data[];
  unrouted: Unrouted[];
  choose: (model: string) => void;
  draft: (item: Unrouted) => void;
}) {
  return (
    <>
      <div className="model-gallery">
        {models.map((model) => {
          // Every model here converses; only what sets one apart is named.
          const tags = model.Capabilities.filter((capability) => capability !== 'Chat');
          return (
            <button key={model.Model} type="button" className="model-card" onClick={() => choose(model.Model)}>
              <span className="model-card-head">
                <strong>{model.Model}</strong>
                <span title={t('modelContext')}>{tokens(model.ContextTokens)}</span>
              </span>
              <Chain models={chain(routes.find((route) => route.Id === model.Model))} />
              <span className="model-tags">
                {tags.map((tag) => (
                  <span key={tag}>{tagName(t, tag)}</span>
                ))}
              </span>
            </button>
          );
        })}
      </div>
      {unrouted.length > 0 && (
        <section className="model-waiting">
          <h2>{t('gatewayUnrouted', { Count: unrouted.length })}</h2>
          <div className="model-gallery">
            {unrouted.map((item) => (
              <button key={String(item.route.Id)} type="button" className="model-card off" onClick={() => draft(item)}>
                <span className="model-card-head">
                  <strong>{String(item.route.Id)}</strong>
                </span>
                <Chain models={chain(item.route)} />
              </button>
            ))}
          </div>
        </section>
      )}
    </>
  );
}
