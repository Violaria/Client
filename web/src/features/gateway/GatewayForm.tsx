import { useEffect, useState, type ReactNode } from 'react';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { configDefinitions, gatewayConfigTypes } from '../../configSchemas.ts';
import { CodeEditor } from '../../app/CodeEditor.tsx';
import { EditorActions, type EditorAction } from '../../app/EditorActions.tsx';
import { toast } from '../../app/Toast.tsx';
import { Fields, type Context } from '../configuration/Fields.tsx';
import { pricedBudget } from './Exchange.tsx';
import { decimal } from './rates.ts';
import { RouteFields } from './RouteFields.tsx';
import { routing } from './routing.ts';
import {
  at,
  materialize,
  object,
  parse,
  put,
  type Buffer,
  type Data,
  type Draft,
  type Path,
} from '../configuration/editor.ts';
import type { Catalog } from '../configuration/schema.ts';
import { operationId, publication, send, type Kind } from './client.ts';

/** A gateway configuration edited as a form, saved as the revision after `expected`. */
export function GatewayForm({
  api,
  t,
  report,
  kind,
  value,
  expected,
  catalog,
  saved,
  heading,
  items = [],
  cancel,
  omit = [],
  fresh = false,
  submit,
}: {
  api: Api;
  t: Translate;
  report: (error: unknown) => void;
  kind: Kind;
  value: Data;
  /** The revision the form replaces, 0 for a new configuration. */
  expected: number;
  catalog: Catalog;
  saved: (value: Data) => void;
  heading?: ReactNode;
  /** What else can be done with the configuration. */
  items?: readonly EditorAction[];
  /** Leaves the form, in a dialog: its buttons then stand at the end. */
  cancel?: () => void;
  /** Fields the page shows elsewhere, such as the instance a policy belongs to. */
  omit?: string[];
  /** A configuration not yet saved, which may be saved as it was opened. */
  fresh?: boolean;
  /** Saves a Host configuration, such as a model binding, in place of a gateway publication. */
  submit?: { type: string; publish: (next: Data) => Promise<Data> };
}) {
  const million = kind === 'Prices' && !!cancel && value.Unit === 'Token' && value.PricePerUnit !== undefined;
  const opened = JSON.stringify(
    { ...value, ...(million ? { PricePerUnit: decimal(String(value.PricePerUnit), 6) } : {}), Revision: expected + 1 },
    null,
    2,
  );
  const [text, setText] = useState(opened);
  const [buffers, setBuffers] = useState<Record<string, Buffer>>({});
  const [json, setJson] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    setText(opened);
    setBuffers({});
  }, [opened]);
  let body: Data | undefined;
  try {
    const parsed = parse(text);
    if (object(parsed)) body = parsed;
  } catch {
    body = undefined;
  }
  const change = (next: unknown, path: Path) => {
    setText(JSON.stringify(next, null, 2));
    setBuffers((current) =>
      Object.fromEntries(Object.entries(current).filter(([, b]) => !path.every((key, i) => b.path[i] === key))),
    );
  };
  const context: Context | undefined = body && {
    kind: (submit ? kind : 'gateway') as never,
    body,
    ...(kind === 'Quotas' ? { budgetApi: api } : {}),
    quoteTokens: !!cancel && kind === 'Prices' && body.Unit === 'Token',
    ...(kind === 'Prices' ? { price: expected ? ('existing' as const) : ('new' as const) } : {}),
    catalog,
    buffers,
    t,
    errors: [],
    set: (path, next) => {
      const updated = put(body, path, next);
      change(updated, path);
      // Switching a route on or off takes effect at once.
      if (kind === 'Routes' && path.length === 1 && path[0] === 'Enabled')
        void save(JSON.stringify(updated, null, 2), true);
    },
    buffer: (path, input, type) =>
      setBuffers((current) => ({ ...current, [JSON.stringify(path)]: { path, text: input, type } })),
    remove: (path) => {
      const parent = at(body, path.slice(0, -1));
      const last = path[path.length - 1]!;
      let next: unknown;
      if (Array.isArray(parent)) next = parent.filter((_, i) => i !== last);
      else if (object(parent)) next = Object.fromEntries(Object.entries(parent).filter(([key]) => key !== last));
      else return;
      change(path.length > 1 ? put(body, path.slice(0, -1), next) : next, path);
    },
    append: (path, item) => {
      const list = at(body, path);
      change(put(body, path, [...(Array.isArray(list) ? list : []), item]), path);
    },
  };
  // Candidates that all name models are edited as model choices.
  const models =
    kind === 'Routes' &&
    Array.isArray(body?.Candidates) &&
    body.Candidates.every((c) => object(c) && object(c.Target) && c.Target.Kind === 'Model');
  const root = {
    $defs: models
      ? { ...configDefinitions, GatewayTargetRef: { $ref: '#/$defs/GatewayModelTargetRef' } }
      : configDefinitions,
  };
  const changed = fresh || text !== opened || Object.keys(buffers).length > 0;
  async function save(current = text, instant = false) {
    setBusy(true);
    try {
      const draft = { kind: 'Instances', text: current, buffers, expected: String(expected), mode: 'form' } as Draft;
      const next: Data = { ...materialize(draft), Revision: expected + 1 };
      if (kind === 'Quotas' && Array.isArray(next.Limits))
        for (const l of next.Limits)
          if (object(l) && l.Currency && Array.isArray(l.ExchangeRates)) {
            l.ExchangeRates = await Promise.all(
              l.ExchangeRates.map((r) => pricedBudget(api, String(r.From), String(l.Currency))),
            );
          }
      if (kind === 'Prices' && cancel && next.Unit === 'Token' && next.PricePerUnit !== undefined)
        next.PricePerUnit = decimal(String(next.PricePerUnit), -6);
      // A route saved under another name: a draft takes the name's next revision, a saved route is renamed.
      const renamed = kind === 'Routes' && typeof next.Id === 'string' && next.Id !== value.Id;
      const routes = routing(api);
      const published = submit
        ? await submit.publish(next)
        : !renamed
          ? await send<Data>(api, publication(kind, next, expected, operationId()))
          : fresh
            ? await (async () => {
                const last = await routes.lastRevision(String(next.Id));
                return send<Data>(api, publication(kind, { ...next, Revision: last + 1 }, last, operationId()));
              })()
            : await routes.rename({ ...next, Id: value.Id, Revision: expected }, String(next.Id));
      toast(t('configPublished'));
      // A gateway publication answers with the configuration and its kind.
      saved(object(published.Value) && typeof published.Kind === 'string' ? published.Value : published);
    } catch (error) {
      if (instant) setText(opened);
      report(error);
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="gateway-form">
      {!cancel && (
        <header>
          {heading}
          <EditorActions
            t={t}
            items={[
              ...items,
              {
                label: t(json ? 'configForm' : 'configJson'),
                icon: json ? 'list' : 'code',
                select: () => setJson(!json),
              },
              ...(changed && !fresh
                ? [
                    {
                      label: t('configDiscard'),
                      icon: 'undo' as const,
                      disabled: busy,
                      select: () => {
                        setText(opened);
                        setBuffers({});
                      },
                    },
                  ]
                : []),
            ]}
            save={{ disabled: busy || !changed || !body, select: () => void save() }}
          />
        </header>
      )}
      {json || !context ? (
        <CodeEditor value={text} onChange={setText} t={t} />
      ) : kind === 'Routes' ? (
        <RouteFields context={context} root={root} t={t} />
      ) : (
        <Fields
          context={context}
          schema={{ $ref: `#/$defs/${submit?.type ?? gatewayConfigTypes[kind as keyof typeof gatewayConfigTypes]}` }}
          root={root}
          omit={[...(expected > 0 || kind === 'Prices' ? ['Id'] : []), ...omit]}
        />
      )}
      {cancel && (
        <div className="actions">
          <button type="button" className="quiet" onClick={cancel}>
            {t('apiKeyCancel')}
          </button>
          <button type="button" className="primary" disabled={busy || !changed || !body} onClick={() => void save()}>
            {t('save')}
          </button>
        </div>
      )}
    </section>
  );
}
