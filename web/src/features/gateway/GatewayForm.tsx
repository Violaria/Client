import { useEffect, useState, type ReactNode } from 'react';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { configDefinitions, gatewayConfigTypes } from '../../configSchemas.ts';
import { CodeEditor } from '../../app/CodeEditor.tsx';
import { toast } from '../../app/Toast.tsx';
import { Fields, type Context } from '../configuration/Fields.tsx';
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
  actions,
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
  actions?: ReactNode;
  /** Fields the page shows elsewhere, such as the instance a policy belongs to. */
  omit?: string[];
  /** A configuration not yet saved, which may be saved as it was opened. */
  fresh?: boolean;
  /** Saves a Host configuration, such as a model binding, in place of a gateway publication. */
  submit?: { type: string; publish: (next: Data) => Promise<Data> };
}) {
  const opened = JSON.stringify({ ...value, revision: expected + 1 }, null, 2);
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
    catalog,
    buffers,
    t,
    errors: [],
    set: (path, next) => {
      const updated = put(body, path, next);
      change(updated, path);
      // Switching a route on or off takes effect at once.
      if (kind === 'routes' && path.length === 1 && path[0] === 'enabled')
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
    kind === 'routes' &&
    Array.isArray(body?.candidates) &&
    body.candidates.every((c) => object(c) && object(c.target) && c.target.kind === 'model');
  const root = {
    $defs: models
      ? { ...configDefinitions, GatewayTargetRef: { $ref: '#/$defs/GatewayModelTargetRef' } }
      : configDefinitions,
  };
  const changed = fresh || text !== opened || Object.keys(buffers).length > 0;
  async function save(current = text, instant = false) {
    setBusy(true);
    try {
      const draft = { kind: 'instances', text: current, buffers, expected: String(expected), mode: 'form' } as Draft;
      const next: Data = { ...materialize(draft), revision: expected + 1 };
      // A route saved under another name: a draft takes the name's next revision, a saved route is renamed.
      const renamed = kind === 'routes' && typeof next.id === 'string' && next.id !== value.id;
      const routes = routing(api);
      const published = submit
        ? await submit.publish(next)
        : !renamed
          ? await send<Data>(api, publication(kind, next, expected, operationId()))
          : fresh
            ? await (async () => {
                const last = await routes.lastRevision(String(next.id));
                return send<Data>(api, publication(kind, { ...next, revision: last + 1 }, last, operationId()));
              })()
            : await routes.rename({ ...next, id: value.id, revision: expected }, String(next.id));
      toast(t('configPublished'));
      // A gateway publication answers with the configuration and its kind.
      saved(object(published.value) && typeof published.kind === 'string' ? published.value : published);
    } catch (error) {
      if (instant) setText(opened);
      report(error);
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="gateway-form">
      <header>
        {heading}
        <div className="gateway-form-actions">
          <button type="button" className="quiet" aria-pressed={json} onClick={() => setJson(!json)}>
            {t('configJson')}
          </button>
          {actions}
          <button type="button" className="primary" disabled={busy || !changed || !body} onClick={() => void save()}>
            {t('save')}
          </button>
        </div>
      </header>
      {json || !context ? (
        <CodeEditor value={text} onChange={setText} t={t} />
      ) : kind === 'routes' ? (
        <RouteFields context={context} root={root} t={t} />
      ) : (
        <Fields
          context={context}
          schema={{ $ref: `#/$defs/${submit?.type ?? gatewayConfigTypes[kind as keyof typeof gatewayConfigTypes]}` }}
          root={root}
          omit={[...(expected > 0 ? ['id'] : []), ...omit]}
        />
      )}
    </section>
  );
}
