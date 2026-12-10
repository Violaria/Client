import { PromptHistory } from './PromptHistory.tsx';
import { PromptBodies } from './PromptLanguages.tsx';
import { RETRIEVAL } from './knowledge.ts';
import { CodeEditor } from '../../app/CodeEditor.tsx';
import { AddButton, VersionIndex, type IndexRow } from './VersionIndex.tsx';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { History } from './History.tsx';
import { ApiKey } from './ApiKey.tsx';
import {
  BRANCH_NAME,
  ROOT,
  branchNameProblem,
  memberName,
  memberEdits,
  memberView,
  members,
  overrides,
} from './family.ts';
import { base, type Catalog } from './schema.ts';
import { naturalOrder } from './roster.ts';
import { instanceName } from './instanceName.ts';
import { equal, object, withRevision, withoutRevision, type Data, type Path } from './editor.ts';
import { ResearchCatalog } from './ResearchCatalog.tsx';
import { WorkflowSession, type WorkflowSessionProps } from './WorkflowSession.tsx';
import type { Editors, Kind } from './editor.ts';
import type { Context } from './Fields.tsx';
import { supports, type Api } from '../../api.ts';
import { WorkflowCanvas } from './WorkflowCanvas.tsx';
import { WorkflowCheck } from './WorkflowCheck.tsx';
import type { Translate } from '../../l10n.ts';
import { useConfiguration, kinds, kindLabels } from './useConfiguration.ts';
import { inUseMessage } from './deletion.ts';
import { Fields } from './Fields.tsx';
import { ModelRecipeGuide } from './ModelRecipe.tsx';
import { CompositionMap } from './CompositionMap.tsx';
import { catalogPin } from './model.ts';
import type { Bound, Roster } from './roster.ts';
import { Select } from '../../app/Select.tsx';
import { SidePanel, type Panel } from '../../app/SidePanel.tsx';
import { toast } from '../../app/Toast.tsx';
/** The configuration kinds of web research, in the order they reference each other. */
export const researchKinds = ['researchScopes', 'searchInstances', 'searchRecipes'] as const satisfies readonly Kind[];
/** The configuration kinds the model gateway page edits: where models are reached and with which key. */
export const backendKinds = ['instances'] as const satisfies readonly Kind[];
/** Kinds the instance page edits with the instance they belong to, so the general page leaves them out. */
const instanceKinds: readonly Kind[] = ['bindings', 'capabilityBindings'];
const isResearch = (kind: Kind) => (researchKinds as readonly Kind[]).includes(kind);
const isBackend = (kind: Kind) => (backendKinds as readonly Kind[]).includes(kind) || instanceKinds.includes(kind);
/** The remaining kinds grouped by what they configure, each group in reference order: a kind follows the kinds it names. */
const kindGroups = [
  {
    label: 'configGroupAgents',
    kinds: ['prompts', 'skills', 'agents', 'recipes'],
  },
  { label: 'configGroupOrchestration', kinds: ['capabilities', 'workflows'] },
  { label: 'configGroupMemory', kinds: ['memorySpaces', 'memoryArchives'] },
] as const satisfies readonly { label: string; kinds: readonly Kind[] }[];

// The label of an instance ID `Driver@Label`.
const INSTANCE_LABEL = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/;
// Kinds the Host deletes outright; a recipe family member is deleted with its family.
const DELETABLE = new Set<Kind>(['recipes', 'bindings', 'capabilityBindings', 'instances']);

export function Configuration({
  api,
  editors,
  t,
  report,
  changed,
  scope = 'general',
  recipeChoices = [],
  instanceStatus,
  instanceSettings,
  ...sessionProps
}: WorkflowSessionProps & {
  api: Api;
  editors: Editors;
  t: Translate;
  report: (error: unknown) => void;
  changed: () => Promise<void>;
  /** The web research module edits its own kinds and opens on the Host's research service; the model gateway edits backend instances. */
  scope?: 'general' | 'research' | 'backends';
  recipeChoices?: readonly string[];
  /** Connection status of a saved backend instance, shown beneath its form. */
  instanceStatus?: (instance: { id: string; revision: number }, roster?: Roster, tiles?: ReactNode) => ReactNode;
  /** The gateway settings of a saved instance, after its own fields. */
  instanceSettings?: (instance: { id: string; revision: number }, catalog: Catalog) => ReactNode;
}) {
  const research = scope === 'research';
  const backends = scope === 'backends';
  const scopeKinds: readonly Kind[] = research ? researchKinds : backends ? backendKinds : [];
  const supported = supports(api, 'researchProviders');
  const [researchKind, setResearchKind] = useState<Kind>(scopeKinds[0] ?? 'researchScopes'),
    [overview, setOverview] = useState(research);
  const c = useConfiguration(api, editors, report, changed, scopeKinds.length ? researchKind : undefined);
  const catalogOpen = research && supported && overview;
  // Services that answer searches have their own page.
  const searching = new Set(
    backends ? (c.catalog?.drivers ?? []).filter((d) => d.capabilities.includes(RETRIEVAL)).map((d) => d.id) : [],
  );
  const items = searching.size ? c.items.filter((item) => !searching.has(String(item.driver))) : c.items;
  const misplaced = c.kind === 'instances' && searching.has(String(c.body?.driver));
  useEffect(() => {
    if (misplaced) c.discard();
  }, [misplaced]);
  // The general page leaves research kinds and backend instances to their modules.
  useEffect(() => {
    if (!scopeKinds.length && c.store && (isResearch(c.kind) || isBackend(c.kind))) c.setKind('recipes');
  }, [scope, c.kind, !!c.store]);
  function edit(action: () => void) {
    action();
    if (overview) setOverview(false);
  }
  const ungrouped = kinds.filter(
    (k) =>
      !isResearch(k) &&
      !isBackend(k) &&
      k !== 'recipeFamilies' &&
      !kindGroups.some((g) => (g.kinds as readonly Kind[]).includes(k)),
  );
  const context =
    c.body && c.catalog && c.draft
      ? {
          kind: c.kind,
          body: c.body,
          catalog: c.catalog,
          buffers: c.draft.buffers,
          t,
          errors: c.errors,
          // Editing aliases of a model layer pins the parameter catalog they are written against.
          set: (path: Path, value: unknown) => {
            const pin = c.body && c.catalog ? catalogPin(c.kind, c.body, c.catalog, path) : undefined;
            c.set(path, value);
            if (pin) c.set(pin.path, pin.value);
          },
          buffer: (path: Path, text: string, type: Parameters<typeof c.buffer>[2]) => {
            const pin = c.body && c.catalog ? catalogPin(c.kind, c.body, c.catalog, path) : undefined;
            if (!pin) return c.buffer(path, text, type);
            // A complete value written against an older catalog becomes a control of the current one.
            let value: unknown;
            try {
              value = JSON.parse(text);
            } catch {
              return c.buffer(path, text, type);
            }
            c.set(path, value);
            c.set(pin.path, pin.value);
          },
          remove: c.remove,
          append: (path: Path, value: unknown) => {
            const pin = c.body && c.catalog ? catalogPin(c.kind, c.body, c.catalog, path) : undefined;
            c.append(path, value);
            if (pin) c.set(pin.path, pin.value);
          },
        }
      : undefined;
  const families = supports(api, 'namedRecipeBranches');
  const family = c.kind === 'recipeFamilies';
  // Recipe families are edited from the recipe list, one member at a time.
  const shownKind: Kind = family ? 'recipes' : c.kind;
  const [memberOf, setMemberOf] = useState<{ family: string; name: string }>();
  const member =
    family &&
    memberOf?.family === String(c.body?.id ?? '') &&
    memberOf.name in { [ROOT]: 1, ...(object(c.body?.branches) ? c.body.branches : {}) }
      ? memberOf.name
      : ROOT;
  const [history, setHistory] = useState(false);
  const [naming, setNaming] = useState<{ family: string; name: string } | null>(null);
  const naming_ = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (naming) naming_.current?.showModal();
    else naming_.current?.close();
  }, [!!naming]);
  const [creating, setCreating] = useState<string | null>(null);
  const creating_ = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (creating !== null) creating_.current?.showModal();
    else creating_.current?.close();
  }, [creating !== null]);
  const [instancing, setInstancing] = useState<{ driver: string; label: string } | null>(null);
  const instancing_ = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (instancing) instancing_.current?.showModal();
    else instancing_.current?.close();
  }, [!!instancing]);
  const [renaming, setRenaming] = useState<{ family: string; branch?: string; name: string } | null>(null);
  const renaming_ = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (renaming) renaming_.current?.showModal();
    else renaming_.current?.close();
  }, [!!renaming]);
  useEffect(() => setHistory(false), [c.key]);
  // The newest saved version of the open backend instance, whose connection the page reports.
  const savedInstance = (() => {
    const id = c.kind === 'instances' ? c.body?.id : undefined;
    if (typeof id !== 'string') return undefined;
    const saved = c.items.filter((item) => item.id === id).map((item) => Number(item.revision));
    return saved.length ? { id, revision: Math.max(...saved) } : undefined;
  })();
  const latestOf = (items: readonly Data[]) => [
    ...items
      .reduce((map, item) => {
        const id = String(item.id);
        const top = map.get(id);
        if (!top || Number(item.revision) > Number(top.revision)) map.set(id, item);
        return map;
      }, new Map<string, Data>())
      .values(),
  ];
  // What the open instance's driver can serve, and the models already bound on the instance.
  const roster = ((): Roster | undefined => {
    if (!savedInstance || !c.catalog) return undefined;
    const saved = c.items.find(
      (item) => item.id === savedInstance.id && Number(item.revision) === savedInstance.revision,
    );
    const driverId = typeof saved?.driver === 'string' ? saved.driver : undefined;
    const driver = c.catalog.drivers.find((item) => item.id === driverId);
    const on = (item: Data) => object(item.instance) && item.instance.id === savedInstance.id;
    const models = latestOf(c.catalog.configs.bindings as Data[]);
    const services = latestOf(c.catalog.configs.capabilityBindings as Data[]);
    const ownDriver = (item: Data) => (typeof item.driver === 'string' ? { driver: item.driver } : {});
    return {
      driver,
      family: driver
        ? c.catalog.drivers.filter((item) => item === driver || (!!driver.family && item.family === driver.family))
        : [],
      bound: [
        ...models.filter(on).map((item) => ({
          kind: 'bindings' as const,
          id: String(item.id),
          revision: Number(item.revision),
          model: String(item.providerModel),
          tags: Array.isArray(item.capabilities) ? item.capabilities.map(String) : [],
          ...ownDriver(item),
          body: item,
        })),
        ...services.filter(on).map((item) => ({
          kind: 'capabilityBindings' as const,
          id: String(item.id),
          revision: Number(item.revision),
          // A knowledge base is served by no model and goes by its own name.
          model: String(item.model ?? item.id),
          tags: object(item.capability) ? [String(item.capability.id)] : [],
          ...ownDriver(item),
          body: item,
        })),
      ],
      names: new Set([...models, ...services].map((item) => String(item.id))),
      definitions: latestOf(c.catalog.configs.capabilities as Data[]),
      publish: (kind, body) => c.publishNew(kind, body),
      update: (kind, body, expected) => c.publishNew(kind, body, expected),
      catalog: c.catalog,
      ...(supports(api, 'configDeletion')
        ? {
            disconnect: async (bound: Bound) => {
              await c.deleteConfig(bound.kind, bound.id, bound.revision);
            },
          }
        : {}),
    };
  })();
  function selectKind(kind: Kind) {
    edit(() =>
      scopeKinds.length ? setResearchKind(kind) : c.setKind(kind === 'recipes' && families ? 'recipeFamilies' : kind),
    );
  }
  function openMember(item: Data, name: string) {
    edit(() => {
      if (!(family && String(c.body?.id) === String(item.id))) c.open('recipeFamilies', item);
    });
    setMemberOf({ family: String(item.id), name });
  }
  let rows: IndexRow[] | undefined;
  if (!research && shownKind === 'recipes' && families && c.catalog) {
    const familyItems = latestOf(c.catalog.configs.recipeFamilies as Data[]);
    const memberIds = new Set(familyItems.flatMap((item) => [String(item.id), ...members(item).map((m) => m.label)]));
    rows = [];
    for (const item of familyItems) {
      const open = family && String(c.body?.id) === String(item.id);
      const shown: Data = open && c.body ? c.body : item;
      // The family name heads its members: the root first, then each branch by name.
      rows.push({
        key: `${String(item.id)}\u0000family`,
        label: String(item.id),
        heading: true,
        current: false,
        select: () => {},
        add: {
          label: t('recipeNewBranch'),
          title: t('recipeNewBranchTitle', { family: String(item.id) }),
          select: () => {
            if (!(family && String(c.body?.id) === String(item.id))) openMember(item, ROOT);
            setNaming({ family: String(item.id), name: '' });
          },
        },
      });
      for (const m of members(shown))
        rows.push({
          key: m.label,
          label: memberName(m.name),
          depth: 1,
          ...(m.name === ROOT ? { badge: t('recipeFamilyRoot') } : {}),
          current: open && member === m.name,
          select: () => openMember(item, m.name),
        });
    }
    for (const item of latestOf(c.catalog.configs.recipes as Data[]).filter((item) => !memberIds.has(String(item.id))))
      rows.push({
        key: String(item.id),
        label: String(item.id),
        current: c.kind === 'recipes' && String(c.body?.id) === String(item.id),
        select: () => edit(() => c.open('recipes', item)),
      });
  }
  const entries = items;
  const canvas = c.kind === 'workflows' && supports(api, 'workflowDraftCheck');
  // A kind without an open draft opens the latest revision of its first configuration.
  const first = items[0];
  const opening = !catalogOpen && !c.draft && c.store && first ? first : undefined;
  useEffect(() => {
    if (!opening) return;
    // Recipes of a Host with families open the first family at its root.
    if (c.kind === 'recipes' && families) return c.setKind('recipeFamilies');
    const latest = c.items
      .filter((item) => item.id === opening.id)
      .reduce((top, item) => (Number(item.revision) > Number(top.revision) ? item : top));
    c.select(latest);
  }, [opening]);
  useEffect(() => {
    if (c.notice) toast(t(c.notice));
  }, [c.notice]);
  const memberLabel = family && c.body ? `${String(c.body.id ?? '')}@${member}` : undefined;
  const title = memberLabel ?? (c.body && typeof c.body.id === 'string' && c.body.id ? c.body.id : t('configNew'));
  const versions = c.body ? c.items.filter((item) => item.id === c.body?.id) : [];
  // The name each instance shows: that of its newest revision.
  const newestNames = new Map<string, { label: string; badge?: string }>();
  if (c.kind === 'instances') {
    const newest = new Map<string, Data>();
    for (const item of c.items)
      if (Number(item.revision) > Number(newest.get(String(item.id))?.revision ?? 0)) newest.set(String(item.id), item);
    for (const [id, item] of newest) newestNames.set(id, instanceName(item));
  }
  // Whether the open draft differs from the version it was opened from.
  const edited = (() => {
    const draft = c.draft;
    if (!draft) return false;
    if (Object.keys(draft.buffers).length) return true;
    // A draft compares with the saved version it extends; a draft of a new object, with the text it was opened with.
    const saved = c.items.find((item) => item.id === c.body?.id && String(item.revision) === draft.expected);
    const base = saved ? JSON.stringify({ ...saved, revision: Number(saved.revision) + 1 }) : draft.base;
    if (base === undefined) return true;
    try {
      return !equal(JSON.parse(draft.text), JSON.parse(base));
    } catch {
      return true;
    }
  })();
  // A draft opened from an older revision than the newest saved one.
  const newest = versions.reduce<Data | undefined>(
    (top, item) => (Number(item.revision) > Number(top?.revision ?? 0) ? item : top),
    undefined,
  );
  const stale =
    !!c.draft &&
    !c.draft.pending &&
    c.draft.expected !== '0' &&
    !!newest &&
    Number(newest.revision) > Number(c.draft.expected);
  function openNewest() {
    if (!newest) return;
    c.discard();
    c.select(newest);
  }
  useEffect(() => {
    if (stale && !edited) openNewest();
  }, [stale, edited, newest?.revision]);
  // A rename applies to the saved family, so the open draft must match its newest version.
  const savedFamily = family
    ? versions.reduce<Data | undefined>(
        (top, item) => (Number(item.revision) > Number(top?.revision ?? 0) ? item : top),
        undefined,
      )
    : undefined;
  const unsaved = !savedFamily || !c.body || !equal({ ...c.body, revision: 0 }, { ...savedFamily, revision: 0 });
  // A new instance is named by its driver and a label the operator chooses.
  const instanceId = instancing ? `${instancing.driver}@${instancing.label}` : '';
  const instanceProblem = !instancing
    ? undefined
    : !instancing.driver || !INSTANCE_LABEL.test(instancing.label)
      ? ('instanceLabelInvalid' as const)
      : (c.catalog?.configs.instances ?? []).some((item) => item.id === instanceId)
        ? ('instanceTaken' as const)
        : undefined;
  // The saved configuration the open draft deletes: a recipe family from its root, or a standalone item.
  const deletable = (() => {
    const id = c.body?.id;
    if (typeof id !== 'string' || !supports(api, 'configDeletion')) return undefined;
    if (family ? member !== ROOT : !DELETABLE.has(c.kind)) return undefined;
    const saved = versions.map((item) => Number(item.revision));
    return saved.length ? { kind: c.kind, id, revision: Math.max(...saved) } : undefined;
  })();
  async function deleteOpen() {
    if (!deletable) return;
    const members = family && object(c.body?.branches) ? Object.keys(c.body.branches) : [];
    const question = family
      ? t('recipeFamilyDeleteConfirm', {
          name: deletable.id,
          members: [deletable.id, ...members.map((branch) => `${deletable.id}@${branch}`)].join(t('listSeparator')),
        })
      : c.kind === 'instances'
        ? t('instanceDeleteConfirm', { name: deletable.id })
        : t('configDeleteConfirm', { kind: t(kindLabels[c.kind]), name: deletable.id });
    if (!confirm(question)) return;
    try {
      await c.deleteConfig(deletable.kind, deletable.id, deletable.revision);
      setHistory(false);
      toast(t('configDeleted', { name: deletable.id }));
    } catch (error) {
      const refused = inUseMessage(t, error, deletable.id);
      if (refused) toast(refused, 'bad');
      else report(error);
    }
  }
  function renameProblem(target: { family: string; branch?: string; name: string }) {
    if (target.branch) return c.body ? branchNameProblem(c.body, target.name) : 'recipeBranchNameInvalid';
    if (!BRANCH_NAME.test(target.name) || target.name.toLowerCase() === ROOT) return 'recipeBranchNameInvalid';
    const taken = [
      ...((c.catalog?.configs.recipeFamilies ?? []) as Data[]),
      ...((c.catalog?.configs.recipes ?? []) as Data[]),
    ].some((item) => {
      const id = String(item.id);
      return id === target.name || id.startsWith(`${target.name}@`);
    });
    return taken ? 'recipeNameTaken' : undefined;
  }
  const renameUnchanged = !!renaming && renaming.name === (renaming.branch ?? renaming.family);
  const renameIssue = renaming && renaming.name && !renameUnchanged ? renameProblem(renaming) : undefined;
  // The member being edited, seen as a recipe of its own.
  let memberContext: Context | undefined;
  let changes: { path: Path; value: unknown }[] = [];
  if (family && context && c.draft) {
    const edits = memberEdits(context.body, member, { set: c.set, remove: c.remove });
    const view = memberView(member, c.draft.buffers, c.errors);
    memberContext = {
      ...context,
      kind: 'recipes',
      body: { id: memberLabel, ...edits.body },
      buffers: view.buffers,
      errors: view.errors,
      set: edits.set,
      remove: edits.remove,
      append: edits.append,
      buffer: (path, text, type) =>
        c.buffer([...(member === ROOT ? [ROOT] : ['branches', member]), ...path], text, type),
    };
    changes = overrides(context.body, member);
    if (member !== ROOT) {
      const changed = changes.map((change) => change.path);
      memberContext.override = {
        // A field shows as one control even when the branch sets something inside it.
        at: (path) => changed.some((other) => path.every((key, i) => other[i] === key)),
        inherit: (path) => c.remove(['branches', member, ...path]),
      };
    }
  }
  const recipeSchema = base('recipes');
  const panels: Panel[] = [];
  if (c.draft && c.kind === 'workflows' && supports(api, 'workflowDraftCheck'))
    panels.push({
      key: 'check',
      label: t('workflowPanelCheck'),
      content: (
        <WorkflowCheck
          key={JSON.stringify([api.hostId, c.key, sessionProps.session])}
          inspectDraft={(draft) =>
            c.inspectDraft(draft, api.holds('sessions:read') && sessionProps.session ? sessionProps.session : undefined)
          }
          draft={c.draft}
          t={t}
          identity={c.key!}
          revisions={c.items}
        />
      ),
    });
  if (c.draft && canvas && c.store && c.catalog && supports(api, 'workflowTrials') && api.holds('sessions:read'))
    panels.push({
      key: 'trial',
      label: t('workflowPanelTrial'),
      content: (
        <WorkflowSession
          key={JSON.stringify([api.hostId, sessionProps.session, c.key])}
          {...sessionProps}
          api={api}
          t={t}
          report={report}
          openCandidate={c.openCandidate}
          findJob={c.findTrialJob}
          draft={c.draft}
          nodes={c.catalog.nodes ?? []}
        />
      ),
    });
  return (
    <main className="configuration">
      <aside className="config-navigation">
        {!backends && (
          <div className="config-nav-head">
            <h1>{t(research ? 'researchTitle' : 'configuration')}</h1>
            <AddButton
              label={t(family ? 'recipeNewFamily' : 'configNew')}
              disabled={!c.store}
              onClick={() => (family ? setCreating('') : edit(() => c.create()))}
            />
          </div>
        )}
        {!backends && (
          <Select aria-label={t('kind')} value={shownKind} onChange={(e) => selectKind(e.target.value as Kind)}>
            {scopeKinds.length
              ? scopeKinds.map((k) => (
                  <option key={k} value={k}>
                    {t(kindLabels[k])}
                  </option>
                ))
              : [
                  ...kindGroups.map((group) => (
                    <optgroup key={group.label} label={t(group.label)}>
                      {group.kinds.map((k) => (
                        <option key={k} value={k}>
                          {t(kindLabels[k])}
                        </option>
                      ))}
                    </optgroup>
                  )),
                  ...ungrouped.map((k) => (
                    <option key={k} value={k}>
                      {t(kindLabels[k])}
                    </option>
                  )),
                ]}
          </Select>
        )}
        <VersionIndex
          t={t}
          rows={rows}
          {...(backends && c.store
            ? {
                create: {
                  label: t('configNewKind', { kind: t(kindLabels[c.kind]) }),
                  select: () =>
                    c.kind === 'instances'
                      ? setInstancing({
                          driver: c.catalog?.drivers.find((driver) => !searching.has(driver.id))?.id ?? '',
                          label: '',
                        })
                      : edit(() => c.create()),
                },
              }
            : {})}
          entries={[
            ...(research && supported
              ? [
                  {
                    key: 'research',
                    id: 'research',
                    label: t('researchOverview'),
                    current: catalogOpen,
                    select: () => setOverview(true),
                  },
                ]
              : []),
            ...entries
              .map((item) => ({
                key: `${item.id}:${item.revision}`,
                id: String(item.id),
                ...(c.kind === 'instances' ? instanceName(item) : {}),
                revision: Number(item.revision),
                current: !catalogOpen && c.isSelected(item),
                select: () => edit(() => c.select(item)),
              }))
              // Instances read by the name of their newest revision, so they are ordered by it, then by driver.
              .toSorted((a, b) => {
                if (c.kind !== 'instances') return 0;
                const x = newestNames.get(a.id) ?? { label: a.id },
                  y = newestNames.get(b.id) ?? { label: b.id };
                return naturalOrder(x.label, y.label) || naturalOrder(x.badge ?? '', y.badge ?? '');
              }),
          ]}
        />
      </aside>
      {catalogOpen ? (
        <ResearchCatalog catalog={c.catalog?.research} refresh={c.refreshResearch} report={report} t={t} />
      ) : (
        <section className="config-editor" aria-label={t('draft')}>
          {!c.store ? (
            <p>{t('configStorage')}</p>
          ) : !c.draft ? (
            <p>{t('configSelect')}</p>
          ) : (
            <>
              <header className="editor-head">
                <div className="editor-title">
                  <h2>
                    {family && c.body
                      ? String(c.body.id ?? '')
                      : c.kind === 'instances' && c.body?.id
                        ? instanceName(c.body).label
                        : title}
                  </h2>
                  {family && c.body && <span className="tag">{memberName(member)}</span>}
                  {c.kind === 'instances' && c.body?.id ? (
                    <span className="tag">{instanceName(c.body).badge}</span>
                  ) : null}
                  <div className="actions config-mode" role="group" aria-label={t('draft')}>
                    <button
                      type="button"
                      aria-pressed={c.draft.mode === 'form' || (c.draft.mode === 'canvas' && !canvas)}
                      onClick={() => c.mode('form')}
                    >
                      {t('configForm')}
                    </button>
                    <button type="button" aria-pressed={c.draft.mode === 'json'} onClick={() => c.mode('json')}>
                      {t('configJson')}
                    </button>
                    {canvas && (
                      <button type="button" aria-pressed={c.draft.mode === 'canvas'} onClick={() => c.mode('canvas')}>
                        {t('workflowCanvas')}
                      </button>
                    )}
                  </div>
                  {edited && <span className="tag wait">{t('configUnsaved')}</span>}
                </div>
                <div className="editor-actions">
                  {family && c.body && supports(api, 'recipeRename') && (
                    <button
                      type="button"
                      className="quiet"
                      disabled={c.busy || !!c.draft.pending}
                      onClick={() => {
                        const id = String(c.body?.id ?? '');
                        setRenaming(
                          member === ROOT ? { family: id, name: id } : { family: id, branch: member, name: member },
                        );
                      }}
                    >
                      {t('recipeRename')}
                    </button>
                  )}
                  {family && member !== ROOT && (
                    <button
                      type="button"
                      className="danger"
                      disabled={c.busy || !!c.draft.pending}
                      onClick={() => {
                        // The family is saved at once without the branch, with any change still open in it.
                        const question = edited
                          ? t('recipeBranchDeleteEdited', { name: member, family: String(c.body?.id ?? '') })
                          : t('recipeBranchDeleteConfirm', { name: member });
                        if (!confirm(question)) return;
                        c.remove(['branches', member]);
                        setMemberOf(undefined);
                        void c.publish();
                      }}
                    >
                      {t('recipeBranchDelete')}
                    </button>
                  )}
                  {deletable && (
                    <button
                      type="button"
                      className="danger"
                      disabled={c.busy || !!c.draft.pending}
                      onClick={() => void deleteOpen()}
                    >
                      {t('configDelete')}
                    </button>
                  )}
                  {(versions.length > 1 || (edited && versions.length > 0)) && (
                    <button
                      type="button"
                      className="quiet history-toggle"
                      aria-pressed={history}
                      onClick={() => setHistory(!history)}
                    >
                      {t('configVersions')}
                    </button>
                  )}
                  <button
                    type="button"
                    className="primary"
                    disabled={
                      c.busy ||
                      !!c.draft.pending ||
                      c.errors.length > 0 ||
                      !!c.parseError ||
                      (!edited && c.draft.expected !== '0')
                    }
                    onClick={() => void c.publish()}
                  >
                    {t('save')}
                  </button>
                </div>
              </header>
              {stale && edited && !c.conflict && newest && (
                <aside className="banner wait" role="status">
                  <p>{t('configNewerSaved', { revision: String(newest.revision), expected: c.draft.expected })}</p>
                  <button type="button" disabled={c.busy} onClick={() => void c.rebase()}>
                    {t('rebaseDraft')}
                  </button>
                  <button type="button" disabled={c.busy} onClick={openNewest}>
                    {t('configUseNewest', { revision: String(newest.revision) })}
                  </button>
                </aside>
              )}
              {c.conflict && (
                <aside className="banner wait" role="status">
                  <p>{t('revisionConflict', { target: c.conflict })}</p>
                  <button type="button" disabled={c.busy} onClick={() => void c.rebase()}>
                    {t('rebaseDraft')}
                  </button>
                </aside>
              )}
              {c.draft.pending && (
                <aside className="banner wait" role="status">
                  <p>{t('configUncertain')}</p>
                  <button type="button" disabled={c.busy} onClick={() => void c.publish(false)}>
                    {t('configCheck')}
                  </button>
                  <button type="button" disabled={c.busy} onClick={() => void c.publish(true)}>
                    {t('configRetry')}
                  </button>
                </aside>
              )}
              {c.errors.length > 0 && (
                <aside className="banner bad config-errors" role="status">
                  <p>{t('configInvalidFields', { paths: c.errors.map((p) => p.join('.') || 'JSON').join(', ') })}</p>
                </aside>
              )}
              <div
                className={
                  (panels.length && c.draft.mode !== 'canvas') || history ? 'editor-body with-side' : 'editor-body'
                }
              >
                <fieldset className="config-controls" disabled={c.busy}>
                  {c.draft.mode === 'json' ? (
                    <CodeEditor
                      className="config-raw"
                      label={title}
                      value={withoutRevision(c.draft.text)}
                      onChange={(text) => c.text(withRevision(text, c.draft!.text))}
                      rows={24}
                      invalid={!!c.parseError}
                      t={t}
                    />
                  ) : c.parseError || !c.body ? (
                    <p className="banner bad">{t('configInput')}</p>
                  ) : !context ? (
                    <p>{t('loading')}</p>
                  ) : c.draft.mode === 'canvas' && canvas ? (
                    <WorkflowCanvas
                      key={c.key}
                      context={context}
                      layout={c.draft.layout ?? {}}
                      move={c.move}
                      panels={panels}
                    />
                  ) : memberContext ? (
                    <>
                      <CompositionMap
                        api={api}
                        t={t}
                        recipe={memberContext.body}
                        configs={{ ...memberContext.catalog.configs, routes: memberContext.catalog.routes ?? [] }}
                        open={(ref) => {
                          const kind = ref.kind as Kind;
                          const item = latestOf((c.catalog?.configs[kind] ?? []) as Data[]).find(
                            (x) => x.id === ref.id,
                          );
                          if (item && !isResearch(kind) && !isBackend(kind)) c.open(kind, item);
                        }}
                      />
                      <Fields
                        key={`${c.key}\u0000${member}`}
                        schema={recipeSchema.schema}
                        root={recipeSchema.root}
                        context={memberContext}
                        omit={
                          memberContext.body.modelRoute
                            ? ['id', 'modelBinding', 'modelBindings', 'modelRoutes']
                            : ['id']
                        }
                      />
                    </>
                  ) : (
                    <>
                      {c.kind === 'instances' ? (
                        (() => {
                          // The driver, the API key and the connection read as one row of indicators.
                          const tiles = (
                            <>
                              <ModelRecipeGuide context={context} tiles />
                              <ApiKey
                                api={api}
                                t={t}
                                report={report}
                                instance={String(context.body.id ?? '')}
                                secretRef={
                                  typeof context.body.secretRef === 'string' ? context.body.secretRef : undefined
                                }
                                use={(reference) => c.set(['secretRef'], reference)}
                                tile
                              />
                            </>
                          );
                          return (
                            <>
                              {instanceStatus && savedInstance ? (
                                instanceStatus(savedInstance, roster, tiles)
                              ) : (
                                <dl className="health-indicators instance-facts">{tiles}</dl>
                              )}
                            </>
                          );
                        })()
                      ) : (
                        <ModelRecipeGuide context={context} />
                      )}
                      {c.kind === 'prompts' && <PromptBodies key={c.key} context={context} />}
                      <Fields
                        key={c.key}
                        schema={c.schema.schema}
                        root={c.schema.root}
                        context={context}
                        omit={
                          c.kind === 'prompts'
                            ? ['variants', 'content']
                            : c.kind === 'instances'
                              ? ['secretRef', 'id', ...(savedInstance ? ['driver'] : [])]
                              : c.kind === 'recipes' && context.body.modelRoute
                                ? ['modelBinding', 'modelBindings', 'modelRoutes']
                                : c.kind === 'agents'
                                  ? ['modelBinding']
                                  : []
                        }
                      />
                      {c.kind === 'instances' &&
                        instanceSettings &&
                        savedInstance &&
                        c.catalog &&
                        instanceSettings(savedInstance, c.catalog)}
                    </>
                  )}
                </fieldset>
                {history ? (
                  <History
                    versions={versions}
                    inspect={
                      c.kind === 'prompts'
                        ? (version) => (
                            <PromptHistory
                              key={Number(version.revision)}
                              version={version}
                              api={api}
                              report={report}
                              t={t}
                            />
                          )
                        : undefined
                    }
                    restore={(version) => {
                      c.restore(version);
                      toast(t('historyRestored', { revision: String(version.revision) }));
                    }}
                    edited={edited}
                    discard={() => {
                      const latest = versions.reduce((top, item) =>
                        Number(item.revision) > Number(top.revision) ? item : top,
                      );
                      c.discard();
                      c.select(latest);
                      toast(t('historyReverted', { revision: String(latest.revision) }));
                    }}
                    close={() => setHistory(false)}
                    t={t}
                  />
                ) : (
                  panels.length > 0 &&
                  (c.draft.mode !== 'canvas' || !context) && (
                    <SidePanel panels={panels} label={t('workflowInspector')} />
                  )
                )}
              </div>
            </>
          )}
        </section>
      )}
      <dialog ref={naming_} className="branch-dialog" onClose={() => setNaming(null)}>
        {naming && (
          <form
            method="dialog"
            onSubmit={(event) => {
              const problem = c.body ? branchNameProblem(c.body, naming.name) : 'recipeBranchNameInvalid';
              if (problem) {
                event.preventDefault();
                return;
              }
              c.set(['branches', naming.name], {});
              setMemberOf({ family: naming.family, name: naming.name });
            }}
          >
            <h3>{t('recipeNewBranchTitle', { family: naming.family })}</h3>
            <label>
              {t('recipeBranchName')}
              <input
                value={naming.name}
                autoFocus
                onChange={(event) => setNaming({ ...naming, name: event.target.value.trim() })}
                aria-invalid={!!naming.name && !!c.body && !!branchNameProblem(c.body, naming.name)}
              />
            </label>
            <p className="muted">
              {naming.name && c.body && branchNameProblem(c.body, naming.name)
                ? t(branchNameProblem(c.body, naming.name)!)
                : t('recipeBranchHint', { family: naming.family })}
            </p>
            <div className="actions">
              <button type="button" className="quiet" onClick={() => setNaming(null)}>
                {t('apiKeyCancel')}
              </button>
              <button
                className="primary"
                disabled={!naming.name || !c.body || !!branchNameProblem(c.body, naming.name)}
              >
                {t('recipeBranchCreate')}
              </button>
            </div>
          </form>
        )}
      </dialog>
      <dialog ref={creating_} className="branch-dialog" onClose={() => setCreating(null)}>
        {creating !== null && (
          <form
            method="dialog"
            onSubmit={(event) => {
              const name = creating;
              if (!name || renameProblem({ family: '', name })) {
                event.preventDefault();
                return;
              }
              edit(() => c.create(name));
              setMemberOf({ family: name, name: ROOT });
            }}
          >
            <h3>{t('recipeNewFamily')}</h3>
            <label>
              {t('recipeFamilyName')}
              <input
                value={creating}
                autoFocus
                onChange={(event) => setCreating(event.target.value.trim())}
                aria-invalid={!!creating && !!renameProblem({ family: '', name: creating })}
              />
            </label>
            {creating && renameProblem({ family: '', name: creating }) && (
              <p className="muted">{t(renameProblem({ family: '', name: creating })!)}</p>
            )}
            <div className="actions">
              <button type="button" className="quiet" onClick={() => setCreating(null)}>
                {t('apiKeyCancel')}
              </button>
              <button className="primary" disabled={!creating || !!renameProblem({ family: '', name: creating })}>
                {t('recipeBranchCreate')}
              </button>
            </div>
          </form>
        )}
      </dialog>
      <dialog ref={instancing_} className="branch-dialog" onClose={() => setInstancing(null)}>
        {instancing && (
          <form
            method="dialog"
            onSubmit={(event) => {
              if (instanceProblem) {
                event.preventDefault();
                return;
              }
              const { driver } = instancing;
              edit(() => c.create(instanceId, { driver }));
            }}
          >
            <h3>{t('instanceNew')}</h3>
            <label>
              {t('instanceLabel')}
              <input
                value={instancing.label}
                autoFocus
                onChange={(event) => setInstancing({ ...instancing, label: event.target.value.trim() })}
                aria-invalid={!!instancing.label && !!instanceProblem}
              />
            </label>
            <label>
              {t('instanceDriver')}
              <Select
                value={instancing.driver}
                onChange={(event) => setInstancing({ ...instancing, driver: event.target.value })}
              >
                {(c.catalog?.drivers ?? [])
                  .filter((driver) => !searching.has(driver.id))
                  .map((driver) => (
                    <option key={driver.id} value={driver.id}>
                      {driver.id}
                    </option>
                  ))}
              </Select>
            </label>
            <p className="muted">
              {!instancing.label || !instanceProblem
                ? t('instanceIdIs', { id: instanceId })
                : instanceProblem === 'instanceTaken'
                  ? t('instanceTaken', { id: instanceId })
                  : t('instanceLabelInvalid')}
            </p>
            <div className="actions">
              <button type="button" className="quiet" onClick={() => setInstancing(null)}>
                {t('apiKeyCancel')}
              </button>
              <button className="primary" disabled={!!instanceProblem}>
                {t('instanceCreate')}
              </button>
            </div>
          </form>
        )}
      </dialog>
      <dialog ref={renaming_} className="branch-dialog" onClose={() => setRenaming(null)}>
        {renaming && (
          <form
            method="dialog"
            onSubmit={async (event) => {
              event.preventDefault();
              if (unsaved || renameUnchanged || !renaming.name || renameIssue || !savedFamily) return;
              const target = renaming;
              try {
                const result = await c.renameRecipe({
                  family: target.family,
                  ...(target.branch ? { branch: target.branch } : {}),
                  name: target.name,
                  expectedRevision: Number(savedFamily.revision),
                });
                setMemberOf({ family: String(result.id), name: target.branch ? target.name : member });
                setRenaming(null);
                toast(t('recipeRenamed', { name: target.branch ? `${target.family}@${target.name}` : target.name }));
              } catch (error) {
                report(error);
              }
            }}
          >
            <h3>
              {renaming.branch
                ? t('recipeRenameBranchTitle', { family: renaming.family, branch: renaming.branch })
                : t('recipeRenameFamilyTitle', { family: renaming.family })}
            </h3>
            <label>
              {t('recipeRenameName')}
              <input
                value={renaming.name}
                autoFocus
                onChange={(event) => setRenaming({ ...renaming, name: event.target.value.trim() })}
                aria-invalid={!!renameIssue}
              />
            </label>
            <p className="muted">
              {unsaved
                ? t('recipeRenameUnsaved')
                : renameIssue
                  ? t(renameIssue)
                  : renaming.branch
                    ? t('recipeRenameBranchHint')
                    : t('recipeRenameFamilyHint', { family: renaming.family })}
            </p>
            <div className="actions">
              <button type="button" className="quiet" onClick={() => setRenaming(null)}>
                {t('apiKeyCancel')}
              </button>
              <button
                className="primary"
                disabled={unsaved || renameUnchanged || !renaming.name || !!renameIssue || c.busy}
              >
                {t('recipeRenameConfirm')}
              </button>
            </div>
          </form>
        )}
      </dialog>
    </main>
  );
}
