import { Failure } from '../../protocol.ts';
import type { Translate } from '../../l10n.ts';
import { kindLabels } from './useConfiguration.ts';
import { object } from './editor.ts';

type Key = Parameters<Translate>[0];
// Referring kinds the Host can name that are not configuration kinds of this page.
const otherKinds: Record<string, Key> = { Triggers: 'triggers', Routes: 'gatewayRoutes' };

/** The message of a deletion the Host refused because other configurations still name `name`. */
export function inUseMessage(t: Translate, error: unknown, name: string): string | undefined {
  if (!(error instanceof Failure) || error.code !== 'Config.InUse' || !object(error.params)) return undefined;
  const references = Array.isArray(error.params.References) ? error.params.References.filter(object) : [];
  const listed = references.map((reference) => {
    const kind = String(reference.Kind);
    const key = kind in kindLabels ? kindLabels[kind as keyof typeof kindLabels] : otherKinds[kind];
    return `${key ? t(key) : kind} ${String(reference.Id)}`;
  });
  return t('configInUse', { Name: name, References: listed.join(t('listSeparator')) });
}
