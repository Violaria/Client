import { useEffect, useMemo, useReducer, useRef, useState, useCallback } from 'react';
import { Api, supports } from '../../api.ts';
import type { Feature } from '../../api.ts';
import { route } from '../../routes.ts';
import { list, send, type Page } from '../gateway/client.ts';
import type { MessageArgs } from '../../messages.ts';
import { digest } from '../../digest.ts';
import { candidateBase, messageCandidate, trialJob, workflowTrialPreview } from './workflowCandidate.ts';
import { Failure, conflicted, validate, validateSnapshot } from '../../protocol.ts';
import { configTypes } from '../../configSchemas.ts';
import { capabilities } from '../research/client.ts';
import { Drafts, Editors, draftKey, revisionIdentity, object, parse, materialize, savedBody } from './editor.ts';
import type { Kind, Data, Path, Buffer, Draft, Position } from './editor.ts';
import { base, initialConfig, configurationIssues } from './schema.ts';
import type { Catalog } from './schema.ts';
import { ConfigurationKinds, ProtocolHeaders } from '@armillary/protocol';
import type { ConfigDeletion, DriverCatalog, WorkflowNodeList, WorkflowCheckResult } from '@armillary/protocol';
export const kinds: readonly Kind[] = ConfigurationKinds.map(([kind]) => kind);
export const kindLabels = {
  researchScopes: 'researchScopes',
  searchInstances: 'researchInstances',
  searchRecipes: 'researchRecipes',
  agents: 'agentDefinition',
  instances: 'instance',
  bindings: 'binding',
  recipes: 'recipe',
  recipeFamilies: 'recipeFamilies',
  prompts: 'prompt',
  skills: 'skill',
  memorySpaces: 'memorySpaces',
  memoryArchives: 'sourceMemoryArchives',
  workflows: 'workflow',
  capabilities: 'capability',
  capabilityBindings: 'capabilityBinding',
} as const satisfies Record<Kind, keyof MessageArgs>;
// A kind the Host serves only with a feature. Without it the kind lists as empty.
const kindFeatures: Partial<Record<Kind, Feature>> = {
  recipeFamilies: 'namedRecipeBranches',
  researchScopes: 'researchProviders',
  searchInstances: 'researchProviders',
  searchRecipes: 'researchProviders',
  memoryArchives: 'sourceBackedMemory',
};
export function useConfiguration(
  api: Api,
  editors: Editors,
  report: (e: unknown) => void,
  changed: () => Promise<void>,
  kindOverride?: Kind,
) {
  const [, render] = useReducer((n) => n + 1, 0),
    [catalog, setCatalog] = useState<Catalog | null>(null),
    [notice, setNotice] = useState<'configPublished' | null>(null),
    // The ID whose draft was refused because a newer revision was published.
    [conflict, setConflict] = useState<string | null>(null);
  const mounted = useRef(true),
    sequence = useRef(0);
  const editorScope = api.identity
    ? JSON.stringify([api.hostId, api.identity.principal.id, digest(api.identity.access)])
    : api.hostId;
  const initialized = useMemo(() => {
    try {
      return {
        ...editors.get(
          sessionStorage,
          editorScope,
          (...args) => api.request(...args),
          api.hostId,
          supports(api, 'namedRecipeBranches') ? 'recipeFamilies' : 'recipes',
        ),
        error: null,
      };
    } catch (error) {
      return { store: null, publisher: null, error };
    }
  }, [api, api.hostId, editorScope, editors]);
  // Both are null when the stored drafts could not be read. That fault is reported below and the editor stays empty.
  const { store, publisher } = initialized;
  useEffect(() => store?.subscribe(render), [store]);
  useEffect(() => {
    mounted.current = true;
    if (initialized.error) report(initialized.error);
    return () => {
      mounted.current = false;
      sequence.current++;
    };
  }, [initialized, report]);
  const load = useCallback(async () => {
    const request = ++sequence.current;
    const [drivers, nodes, research, ...lists] = await Promise.all([
      api.request(route('listDrivers')),
      supports(api, 'workflowComposition') ? api.request(route('listWorkflowNodes')) : { items: [] },
      supports(api, 'researchProviders') ? capabilities(api) : null,
      ...kinds.map((kind) => {
        const feature = kindFeatures[kind];
        return feature && !supports(api, feature) ? [] : api.request(route('listConfig', { kind }));
      }),
    ]);
    validate('DriverCatalog', drivers);
    validate('WorkflowNodeList', nodes);
    const configs = Object.fromEntries(
      kinds.map((kind, i) => {
        const list = lists[i];
        if (!Array.isArray(list)) throw new Failure('protocol.invalid', 'Invalid configuration list');
        list.forEach((v) => validate(configTypes[kind], v));
        return [kind, list];
      }),
    ) as Catalog['configs'];
    // Gateway routes, for the recipe's primary model.
    const routes: Data[] = [];
    let after: string | undefined;
    do {
      const page = await send<Page>(api, list('routes', after));
      routes.push(...page.items.map((item) => item.value as unknown as Data));
      after = page.nextId;
    } while (after);
    if (mounted.current && sequence.current === request)
      setCatalog({
        promptLanguageVariants: supports(api, 'promptLanguageVariants'),
        drivers: (drivers as DriverCatalog).items,
        nodes: (nodes as WorkflowNodeList).items,
        configs,
        research,
        routes,
      });
  }, [api]);
  useEffect(() => {
    void load().catch(report);
  }, [load, report]);
  const kind = kindOverride ?? store?.book.kind ?? 'recipes',
    key = store?.book.active[kind],
    draft = key ? store?.get(key) : undefined;
  let body: Data | undefined, parseError: unknown;
  try {
    if (draft) {
      const value = parse(draft.text);
      if (object(value)) body = value;
      else throw new Failure('config.input', 'Configuration must be an object');
    }
  } catch (e) {
    parseError = e;
  }
  let errors: Path[] = [];
  if (draft && catalog)
    try {
      errors = configurationIssues(kind, savedBody(draft), catalog);
    } catch {
      errors = [[]];
    }
  function act(fn: () => void) {
    try {
      fn();
      setNotice(null);
      setConflict(null);
      render();
    } catch (error) {
      report(error);
    }
  }
  function update(fn: (store: Drafts, key: string) => void) {
    if (store && key) act(() => fn(store, key));
  }
  async function publish(retry = false) {
    if (!publisher || !store || !key || publisher.busy) return;
    if (!draft?.pending && errors.length) {
      report(new Failure('config.input', 'Check highlighted fields'));
      return;
    }
    setNotice(null);
    setConflict(null);
    const published = body;
    try {
      await publisher.publish(key, retry);
      if (mounted.current) {
        setNotice('configPublished');
        // The index shows the accepted revision at once; the reload below replaces it with the Host's list.
        if (published && typeof published.id === 'string' && typeof published.revision === 'number')
          setCatalog((current) => {
            const list = current?.configs[kind] as Data[] | undefined;
            if (!current || !list || list.some((c) => c.id === published.id && c.revision === published.revision))
              return current;
            return { ...current, configs: { ...current.configs, [kind]: [...list, published] } };
          });
      }
      await changed();
    } catch (error) {
      // A refused revision is explained beside the draft with its rebase action.
      if (conflicted(error) && mounted.current) setConflict(typeof body?.id === 'string' ? body.id : '—');
      else report(error);
    } finally {
      try {
        await load();
      } catch (error) {
        report(error);
      }
      if (mounted.current) {
        render();
      }
    }
  }
  return {
    store,
    kind,
    key,
    draft,
    body,
    parseError,
    errors,
    catalog,
    /** Publishes a configuration made outside the drafts, as the revision after `expected`, then reloads the lists. */
    publishNew: async (kind: Kind, body: Data, expected = 0) => {
      const result = await api.request(route('publishConfig', { kind }), body, {
        [ProtocolHeaders.ifMatch]: String(expected),
      });
      validate(configTypes[kind], result);
      await load();
      await changed();
    },
    /** Deletes a saved configuration at its newest revision; an open draft of it is discarded. */
    deleteConfig: async (target: Kind, id: string, expected: number) => {
      const result = await api.request(route('deleteConfig', { kind: target, configId: id }), undefined, {
        [ProtocolHeaders.ifMatch]: String(expected),
      });
      validate('ConfigDeletion', result);
      const deletion = result as ConfigDeletion;
      if (deletion.kind !== target || deletion.id !== id || deletion.revision !== expected)
        throw new Failure('protocol.identity', 'Deletion belongs to another configuration');
      act(() => {
        if (store && key && kind === target && body?.id === id) store.discard(key);
      });
      await load();
      await changed();
      return deletion;
    },
    refreshResearch: async () => {
      if (!catalog) return load();
      const version = sequence.current;
      const research = await capabilities(api);
      if (mounted.current && sequence.current === version) setCatalog((current) => current && { ...current, research });
    },
    busy: publisher?.busy ?? false,
    notice,
    conflict,
    /** Moves the draft onto the latest published revision of its ID after a conflict. */
    rebase: async () => {
      try {
        const id = body?.id;
        const listed = await api.request(route('listConfig', { kind }));
        if (!Array.isArray(listed)) throw new Failure('protocol.invalid', 'Invalid configuration list');
        listed.forEach((v) => validate(configTypes[kind], v));
        const latest = (listed as Data[])
          .filter((item) => item.id === id)
          .reduce<Data | undefined>(
            (top, item) => (Number(item.revision) > Number(top?.revision ?? 0) ? item : top),
            undefined,
          );
        if (!latest || !store || !key)
          throw new Failure('config.missing', 'The configuration is no longer listed', true);
        act(() => store.rebase(key, latest));
        await load();
      } catch (error) {
        report(error);
      }
    },
    schema: base(kind),
    isSelected: (item: Data) => key === draftKey(kind, revisionIdentity(item)),
    items: catalog ? catalog.configs[kind] : [],
    setKind: (kind: Kind) => act(() => store?.switchKind(kind)),
    select: (value: Data) =>
      act(() =>
        store?.select(
          kind,
          { ...value, revision: Number(value.revision) + 1 },
          String(value.revision),
          revisionIdentity(value),
        ),
      ),
    /** Opens the latest revision of a configuration of any kind; recipe families open beside their recipes. */
    open: (target: Kind, value: Data) =>
      act(() =>
        store?.select(
          target,
          { ...value, revision: Number(value.revision) + 1 },
          String(value.revision),
          revisionIdentity(value),
        ),
      ),
    /** Loads a saved version into the open draft; saving makes it the newest version. */
    restore: (version: Data) =>
      update((s, k) => {
        const latest = Number(s.get(k).expected);
        s.change(k, { text: JSON.stringify({ ...version, revision: latest + 1 }, null, 2), buffers: {} });
      }),
    /** Opens a new draft of the current kind, named `id` when given, with `fields` preset. */
    create: (id?: string, fields: Data = {}) =>
      act(() => store?.create(kind, { ...initialConfig(kind), ...fields, ...(id ? { id } : {}) })),
    set: (path: Path, value: unknown) => update((s, k) => s.set(k, path, value)),
    buffer: (path: Path, text: string, type: Buffer['type']) => update((s, k) => s.buffer(k, path, text, type)),
    remove: (path: Path) => update((s, k) => s.remove(k, path)),
    append: (path: Path, value: unknown) => update((s, k) => s.append(k, path, value)),
    text: (text: string) => update((s, k) => s.change(k, { text, buffers: {} })),
    mode: (mode: Draft['mode']) => update((s, k) => s.mode(k, mode)),
    move: (id: string, at: Position) =>
      update((store, key) => {
        const d = store.get(key);
        const nodes = body?.nodes;
        if (!Array.isArray(nodes)) return;
        const ids = new Set(nodes.filter(object).map((node) => node.id));
        const layout = Object.fromEntries(Object.entries(d.layout ?? {}).filter(([id]) => ids.has(id)));
        store.change(key, { layout: { ...layout, [id]: at } });
      }),
    discard: () => update((s, k) => s.discard(k)),
    previewTrial: workflowTrialPreview(api),
    findTrialJob: (session: string, run: string) =>
      trialJob(session, run, (before) =>
        api.request(route('listJobs', { sessionId: session }, before ? { before } : undefined)),
      ),
    openCandidate: async (session: string, messageId: string) => {
      const [snapshot, revisions] = await Promise.all([
        api.request(route('sessionSnapshot', { sessionId: session })),
        api.request(route('listConfig', { kind: 'workflows' })),
      ]);
      const message = validateSnapshot(snapshot, session).messages.find((m) => m.id === messageId);
      const candidate = message && messageCandidate(message);
      if (!candidate || !Array.isArray(revisions))
        throw new Failure('protocol.identity', 'Candidate source is unavailable');
      for (const item of revisions) validate('WorkflowDefinition', item);
      const expected = candidateBase(candidate, revisions);
      if (mounted.current)
        store?.select('workflows', { ...candidate.definition }, expected, JSON.stringify([session, messageId]));
    },
    inspectDraft: async (draft: Draft, sessionId?: string) => {
      const result = await api.request(route('checkWorkflow'), {
        definition: materialize(draft),
        ...(sessionId ? { sessionId } : {}),
      });
      validate('WorkflowCheckResult', result);
      return result as WorkflowCheckResult;
    },
    publish,
    /** Renames a saved recipe family, or one of its branches, and opens the family under its new name. */
    renameRecipe: async (request: { family: string; branch?: string; name: string; expectedRevision: number }) => {
      const result = await api.request(route('renameRecipe'), request);
      validate('RecipeFamily', result);
      const family = result as Data;
      act(() => {
        if (store && key) store.discard(key);
        store?.select(
          'recipeFamilies',
          { ...family, revision: Number(family.revision) + 1 },
          String(family.revision),
          revisionIdentity(family),
        );
      });
      await load();
      await changed();
      return family;
    },
  };
}
