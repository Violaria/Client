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
import { devices as listDevices } from '../folders/folders.ts';
import { Drafts, Editors, draftKey, revisionIdentity, object, parse, materialize, savedBody } from './editor.ts';
import type { Kind, Data, Path, Buffer, Draft, Position } from './editor.ts';
import { base, initialConfig, configurationIssues } from './schema.ts';
import type { Catalog } from './schema.ts';
import { ConfigurationKinds, ProtocolHeaders } from '@armillary/protocol';
import type { ConfigDeletion, DriverCatalog, WorkflowNodeList, WorkflowCheckResult } from '@armillary/protocol';
export const kinds: readonly Kind[] = ConfigurationKinds.map(([kind]) => kind);
export const kindLabels = {
  ResearchScopes: 'researchScopes',
  SearchInstances: 'researchInstances',
  SearchRecipes: 'researchRecipes',
  Agents: 'agentDefinition',
  Instances: 'instance',
  Bindings: 'binding',
  Recipes: 'recipe',
  RecipeFamilies: 'recipeFamilies',
  Prompts: 'prompt',
  Skills: 'skill',
  MemoryArchives: 'sourceMemoryArchives',
  Workflows: 'workflow',
  Capabilities: 'capability',
  CapabilityBindings: 'capabilityBinding',
  Hooks: 'hookTitle',
} as const satisfies Record<Kind, keyof MessageArgs>;
// A kind the Host serves only with a feature. Without it the kind lists as empty.
const kindFeatures: Partial<Record<Kind, Feature>> = {
  RecipeFamilies: 'NamedRecipeBranches',
  ResearchScopes: 'ResearchProviders',
  SearchInstances: 'ResearchProviders',
  SearchRecipes: 'ResearchProviders',
  MemoryArchives: 'SourceBackedMemory',
  Hooks: 'AgentHooks',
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
    ? JSON.stringify([api.hostId, api.identity.Principal.Id, digest(api.identity.Access)])
    : api.hostId;
  const initialized = useMemo(() => {
    try {
      return {
        ...editors.get(
          sessionStorage,
          editorScope,
          (...args) => api.request(...args),
          api.hostId,
          supports(api, 'NamedRecipeBranches') ? 'RecipeFamilies' : 'Recipes',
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
    const [drivers, nodes, research, devices, ...lists] = await Promise.all([
      api.request(route('ListDrivers')),
      supports(api, 'WorkflowComposition') ? api.request(route('ListWorkflowNodes')) : { items: [] },
      supports(api, 'ResearchProviders') ? capabilities(api) : null,
      listDevices(api).catch(() => []),
      ...kinds.map((kind) => {
        const feature = kindFeatures[kind];
        return feature && !supports(api, feature) ? [] : api.request(route('ListConfig', { Kind: kind }));
      }),
    ]);
    validate('DriverCatalog', drivers);
    validate('WorkflowNodeList', nodes);
    const configs = Object.fromEntries(
      kinds.map((kind, i) => {
        const list = lists[i];
        if (!Array.isArray(list)) throw new Failure('Protocol.Invalid', 'Invalid configuration list');
        list.forEach((v) => validate(configTypes[kind], v));
        return [kind, list];
      }),
    ) as Catalog['configs'];
    // Gateway routes, for the recipe's primary model.
    const routes: Data[] = [];
    let after: string | undefined;
    do {
      const page = await send<Page>(api, list('Routes', after));
      routes.push(...page.Items.map((item) => item.Value as unknown as Data));
      after = page.NextId;
    } while (after);
    if (mounted.current && sequence.current === request)
      setCatalog({
        promptLanguageVariants: supports(api, 'PromptLanguageVariants'),
        drivers: (drivers as DriverCatalog).Items,
        nodes: (nodes as WorkflowNodeList).Items,
        configs,
        research,
        routes,
        devices,
      });
  }, [api]);
  useEffect(() => {
    void load().catch(report);
  }, [load, report]);
  const kind = kindOverride ?? store?.book.kind ?? 'Recipes',
    key = store?.book.active[kind],
    draft = key ? store?.get(key) : undefined;
  let body: Data | undefined, parseError: unknown;
  try {
    if (draft) {
      const value = parse(draft.text);
      if (object(value)) body = value;
      else throw new Failure('Config.Input', 'Configuration must be an object');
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
      report(new Failure('Config.Input', 'Check highlighted fields'));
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
        if (published && typeof published.Id === 'string' && typeof published.Revision === 'number')
          setCatalog((current) => {
            const list = current?.configs[kind] as Data[] | undefined;
            if (!current || !list || list.some((c) => c.Id === published.Id && c.Revision === published.Revision))
              return current;
            return { ...current, configs: { ...current.configs, [kind]: [...list, published] } };
          });
      }
      await changed();
    } catch (error) {
      // A refused revision is explained beside the draft with its rebase action.
      if (conflicted(error) && mounted.current) setConflict(typeof body?.Id === 'string' ? body.Id : '—');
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
      const result = await api.request(route('PublishConfig', { Kind: kind }), body, {
        [ProtocolHeaders.IfMatch]: String(expected),
      });
      validate(configTypes[kind], result);
      await load();
      await changed();
    },
    /** Deletes a saved configuration at its newest revision; an open draft of it is discarded. */
    deleteConfig: async (target: Kind, id: string, expected: number) => {
      const result = await api.request(route('DeleteConfig', { Kind: target, ConfigId: id }), undefined, {
        [ProtocolHeaders.IfMatch]: String(expected),
      });
      validate('ConfigDeletion', result);
      const deletion = result as ConfigDeletion;
      if (deletion.Kind !== target || deletion.Id !== id || deletion.Revision !== expected)
        throw new Failure('Protocol.Identity', 'Deletion belongs to another configuration');
      act(() => {
        if (store && key && kind === target && body?.Id === id) store.discard(key);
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
        const id = body?.Id;
        const listed = await api.request(route('ListConfig', { Kind: kind }));
        if (!Array.isArray(listed)) throw new Failure('Protocol.Invalid', 'Invalid configuration list');
        listed.forEach((v) => validate(configTypes[kind], v));
        const latest = (listed as Data[])
          .filter((item) => item.Id === id)
          .reduce<Data | undefined>(
            (top, item) => (Number(item.Revision) > Number(top?.Revision ?? 0) ? item : top),
            undefined,
          );
        if (!latest || !store || !key)
          throw new Failure('Config.Missing', 'The configuration is no longer listed', true);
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
          { ...value, Revision: Number(value.Revision) + 1 },
          String(value.Revision),
          revisionIdentity(value),
        ),
      ),
    /** Opens the latest revision of a configuration of any kind; recipe families open beside their recipes. */
    open: (target: Kind, value: Data) =>
      act(() =>
        store?.select(
          target,
          { ...value, Revision: Number(value.Revision) + 1 },
          String(value.Revision),
          revisionIdentity(value),
        ),
      ),
    /** Loads a saved version into the open draft; saving makes it the newest version. */
    restore: (version: Data) =>
      update((s, k) => {
        const latest = Number(s.get(k).expected);
        s.change(k, { text: JSON.stringify({ ...version, Revision: latest + 1 }, null, 2), buffers: {} });
      }),
    /** Opens a new draft of the current kind, named `id` when given, with `fields` preset. */
    create: (id?: string, fields: Data = {}) =>
      act(() => store?.create(kind, { ...initialConfig(kind), ...fields, ...(id ? { Id: id } : {}) })),
    set: (path: Path, value: unknown) => update((s, k) => s.set(k, path, value)),
    buffer: (path: Path, text: string, type: Buffer['type']) => update((s, k) => s.buffer(k, path, text, type)),
    remove: (path: Path) => update((s, k) => s.remove(k, path)),
    append: (path: Path, value: unknown) => update((s, k) => s.append(k, path, value)),
    text: (text: string) => update((s, k) => s.change(k, { text, buffers: {} })),
    mode: (mode: Draft['mode']) => update((s, k) => s.mode(k, mode)),
    move: (id: string, at: Position) =>
      update((store, key) => {
        const d = store.get(key);
        const nodes = body?.Nodes;
        if (!Array.isArray(nodes)) return;
        const ids = new Set(nodes.filter(object).map((node) => node.Id));
        const layout = Object.fromEntries(Object.entries(d.layout ?? {}).filter(([id]) => ids.has(id)));
        store.change(key, { layout: { ...layout, [id]: at } });
      }),
    discard: () => update((s, k) => s.discard(k)),
    previewTrial: workflowTrialPreview(api),
    findTrialJob: (session: string, run: string) =>
      trialJob(session, run, (before) =>
        api.request(route('ListJobs', { SessionId: session }, before ? { Before: before } : undefined)),
      ),
    openCandidate: async (session: string, messageId: string) => {
      const [snapshot, revisions] = await Promise.all([
        api.request(route('SessionSnapshot', { SessionId: session })),
        api.request(route('ListConfig', { Kind: 'Workflows' })),
      ]);
      const message = validateSnapshot(snapshot, session).Messages.find((m) => m.Id === messageId);
      const candidate = message && messageCandidate(message);
      if (!candidate || !Array.isArray(revisions))
        throw new Failure('Protocol.Identity', 'Candidate source is unavailable');
      for (const item of revisions) validate('WorkflowDefinition', item);
      const expected = candidateBase(candidate, revisions);
      if (mounted.current)
        store?.select('Workflows', { ...candidate.Definition }, expected, JSON.stringify([session, messageId]));
    },
    inspectDraft: async (draft: Draft, sessionId?: string) => {
      const result = await api.request(route('CheckWorkflow'), {
        Definition: materialize(draft),
        ...(sessionId ? { SessionId: sessionId } : {}),
      });
      validate('WorkflowCheckResult', result);
      return result as WorkflowCheckResult;
    },
    publish,
    /** Renames a saved recipe family, or one of its branches, and opens the family under its new name. */
    renameRecipe: async (request: { Family: string; Branch?: string; Name: string; ExpectedRevision: number }) => {
      const result = await api.request(route('RenameRecipe'), request);
      validate('RecipeFamily', result);
      const family = result as Data;
      act(() => {
        if (store && key) store.discard(key);
        store?.select(
          'RecipeFamilies',
          { ...family, Revision: Number(family.Revision) + 1 },
          String(family.Revision),
          revisionIdentity(family),
        );
      });
      await load();
      await changed();
      return family;
    },
  };
}
