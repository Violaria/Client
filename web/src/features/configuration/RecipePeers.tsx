import { at } from './editor.ts';
import type { Context } from './Fields.tsx';

const strings = (value: unknown): string[] =>
  Array.isArray(value) ? value.filter((item): item is string => typeof item === 'string') : [];

/** The Recipes whose Sessions this recipe's Sessions may write to with SessionSend. */
export function RecipePeers({ context }: { context: Context }) {
  const { t } = context;
  const peers = strings(context.body.Peers);
  const { Recipes = [], RecipeFamilies = [] } = context.catalog.configs;
  const own = at(context.body, ['Id']);
  const known = [
    ...new Set([
      ...RecipeFamilies.map((family) => String(family.Id)),
      ...Recipes.map((recipe) => String(recipe.Id)).filter((id) => !id.endsWith('@root')),
      ...peers.filter((peer) => peer !== '*'),
    ]),
  ].sort((a, b) => a.localeCompare(b));
  const write = (next: string[]) => (next.length ? context.set(['Peers'], next) : context.remove(['Peers']));
  const toggle = (peer: string) =>
    write(peers.includes(peer) ? peers.filter((item) => item !== peer) : [...peers, peer]);
  const tile = (peer: string, label: string) => {
    const on = peers.includes(peer);
    return (
      <div key={peer} className={on ? 'tool-tile on' : 'tool-tile'}>
        <button
          type="button"
          className="tool-name"
          aria-pressed={on}
          title={peer === own ? t('recipePeersOwn') : peer}
          onClick={() => toggle(peer)}
        >
          {label}
        </button>
      </div>
    );
  };
  return (
    <div className="recipe-tools">
      <section>
        <h3>{t('recipePeers')}</h3>
        <div className="tool-tiles">
          {tile('*', t('recipePeersEvery'))}
          {known.map((peer) => tile(peer, peer))}
        </div>
      </section>
    </div>
  );
}
