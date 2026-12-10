import { Failure } from '../../protocol.ts';
import type { Translate } from '../../l10n.ts';
import { kindLabels } from './useConfiguration.ts';
import { object } from './editor.ts';

type Key = Parameters<Translate>[0];
// Referring kinds the Host can name that are not configuration kinds of this page.
const otherKinds: Record<string, Key> = { triggers: 'triggers', routes: 'gatewayRoutes' };

/** The message of a deletion the Host refused because other configurations still name `name`. */
export function inUseMessage(t: Translate, error: unknown, name: string): string | undefined {
  if (!(error instanceof Failure) || error.code !== 'config.inUse' || !object(error.params)) return undefined;
  const references = Array.isArray(error.params.references) ? error.params.references.filter(object) : [];
  const listed = references.map((reference) => {
    const kind = String(reference.kind);
    const key = kind in kindLabels ? kindLabels[kind as keyof typeof kindLabels] : otherKinds[kind];
    return `${key ? t(key) : kind} ${String(reference.id)}`;
  });
  return t('configInUse', { name, references: listed.join(t('listSeparator')) });
}
