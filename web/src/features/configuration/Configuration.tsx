import { ProjectFiles } from './PromptSlots.tsx';
import { PromptHistory } from './PromptHistory.tsx';
import { PromptBodies } from './PromptLanguages.tsx';
import { inferenceGroups, connections } from './services.ts';
import { CodeEditor } from '../../app/CodeEditor.tsx';
import { Sidebar, type SidebarRow } from '../../app/Sidebar.tsx';
import { latestItems } from './versions.ts';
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
import { driverName, instanceName, instanceNameProblem, instanceText, newestInstances } from './instanceName.ts';
import { randomId } from '../../id.ts';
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
import { boundRecipe } from './layers.ts';
import { GlobalReach } from './LayerDetails.tsx';
import { Fields } from './Fields.tsx';
import { ModelRecipeGuide } from './ModelRecipe.tsx';
import { RecipeAppearance } from './RecipeAppearance.tsx';
import { RecipeEditor } from './RecipeEditor.tsx';
import { CompositionMap } from './CompositionMap.tsx';
import { catalogPin } from './model.ts';
import type { Bound, Roster } from './roster.ts';
import { Select } from '../../app/Select.tsx';
import { SidePanel, type Panel } from '../../app/SidePanel.tsx';
import { toast } from '../../app/Toast.tsx';
import { send } from '../gateway/client.ts';
import type { GatewayHealthView } from '@armillary/protocol';
import { confirmAction } from '../../app/Confirm.tsx';
import { InstanceGallery } from '../gateway/InstanceGallery.tsx';
import { Segments } from '../inspector/parts.tsx';
import { EditorActions } from '../../app/EditorActions.tsx';
import type { CSSProperties } from 'react';

/** A family's avatar from its root's display: the picture, or its initial on its colour. */
function FamilyAvatar({ family, branch }: { family: Data; branch?: string }) {
  const root = object(family.Root) && object(family.Root.Display) ? family.Root.Display : {};
  const member =
    branch && object(family.Branches) && object(family.Branches[branch]) ? family.Branches[branch] : undefined;
  const display = { ...root, ...(member && object(member.Display) ? member.Display : {}) };
  const avatar = object(display.Avatar) ? display.Avatar : undefined;
  const style = {
    '--recipe-color': typeof display.Color === 'string' ? display.Color : 'var(--muted)',
  } as CSSProperties;
  return (
    <span className="recipe-avatar" style={style} aria-hidden="true">
      {avatar ? (
        <img src={`data:${String(avatar.MediaType)};base64,${String(avatar.Data)}`} alt="" />
      ) : (
        String(family.Id).slice(0, 1).toUpperCase()
      )}
    </span>
  );
}
import { Vacant, Waiting } from '../../app/Placeholder.tsx';
/** The configuration kinds of web research, in the order they reference each other. */
export const researchKinds = ['ResearchScopes', 'SearchInstances', 'SearchRecipes'] as const satisfies readonly Kind[];
/** The configuration kinds the model gateway page edits: where models are reached and with which key. */
export const backendKinds = ['Instances'] as const satisfies readonly Kind[];
/** Kinds the instance page edits with the instance they belong to, so the general page leaves them out. */
const instanceKinds: readonly Kind[] = ['Bindings', 'CapabilityBindings'];
const isResearch = (kind: Kind) => (researchKinds as readonly Kind[]).includes(kind);
const isBackend = (kind: Kind) => (backendKinds as readonly Kind[]).includes(kind) || instanceKinds.includes(kind);
/** The remaining kinds grouped by what they configure, each group in reference order: a kind follows the kinds it names. */
const kindGroups = [
  {
    label: 'configGroupAgents',
    kinds: ['Prompts', 'Skills', 'Agents', 'Recipes'],
  },
  { label: 'configGroupOrchestration', kinds: ['Capabilities', 'Workflows'] },
  { label: 'inspectSettings', kinds: ['GlobalSettings', 'UserSettings', 'WorkspaceSettings'] },
  { label: 'configGroupMemory', kinds: ['MemoryArchives'] },
] as const satisfies readonly { label: string; kinds: readonly Kind[] }[];

// Kinds the Host deletes outright; a recipe family member is deleted with its family.
const DELETABLE = new Set<Kind>(['Recipes', 'Bindings', 'CapabilityBindings', 'Instances', 'Prompts']);

/** The parts of a backend instance, one shown at a time. */
export type InstancePart = 'models' | 'settings' | 'policy' | 'prices';

export function Configuration({
  api,
  editors,
  t,
  report,
  changed,
  scope = 'general',
  recipeChoices = [],
  workspaces = [],
  focusPhone,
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
  workspaces?: string[];
  focusPhone?: string | undefined;
  /** Connection status of a saved backend instance, shown beneath its form. */
  instanceStatus?: (
    instance: { Id: string; Revision: number },
    shown: { roster?: Roster | undefined; tiles?: ReactNode; parts?: ReactNode; models?: boolean },
  ) => ReactNode;
  /** The gateway's settings of a saved instance. */
  instanceSettings?: (
    instance: { Id: string; Revision: number },
    part: 'policy' | 'prices',
    catalog: Catalog,
  ) => ReactNode;
}) {
  const layers = supports(api, 'LayeredSettings');
  const owner = api.identity?.Principal.Id ?? 'LocalOwner';
  const research = scope === 'research';
  const backends = scope === 'backends';
  const scopeKinds: readonly Kind[] = research ? researchKinds : backends ? backendKinds : [];
  const supported = supports(api, 'ResearchProviders');
  const [researchKind, setResearchKind] = useState<Kind>(scopeKinds[0] ?? 'ResearchScopes'),
    [overview, setOverview] = useState(research || backends),
    [instancePart, setInstancePart] = useState<InstancePart>('models');
  const c = useConfiguration(api, editors, report, changed, scopeKinds.length ? researchKind : undefined);
  const catalogOpen = research && supported && overview;
  const galleryOpen = backends && overview;
  const groups = inferenceGroups(c.catalog?.directory);
  const ids = new Set(groups.flatMap(({ group }) => group.Items.map((item) => item.Id)));
  const items = backends ? c.items.filter((item) => ids.has(String(item.Id))) : c.items;
  const misplaced =
    backends &&
    c.kind === 'Instances' &&
    c.catalog?.directory &&
    c.body?.Driver &&
    !groups.some(({ group }) => group.Drivers.includes(String(c.body?.Driver)));
  useEffect(() => {
    if (misplaced) c.discard();
  }, [misplaced]);
  // The general page leaves research kinds and backend instances to their modules.
  useEffect(() => {
    if (!scopeKinds.length && c.store && (isResearch(c.kind) || isBackend(c.kind))) c.setKind('Recipes');
  }, [scope, c.kind, !!c.store]);
  function edit(action: () => void) {
    action();
    if (overview) setOverview(false);
  }
  const ungrouped = kinds.filter(
    (k) =>
      !isResearch(k) &&
      !isBackend(k) &&
      k !== 'RecipeFamilies' &&
      k !== 'Hooks' &&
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
          probed: (instance: Data) =>
            send<GatewayHealthView>(api, { operation: 'Health/Read', input: { Instance: instance } }).then(
              (view) => (object(view.ModelCapabilities) ? view.ModelCapabilities : undefined),
              () => undefined,
            ),
          previewPrompt: c.previewPrompt,
          promptDocuments: c.promptDocuments,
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
  const families = supports(api, 'NamedRecipeBranches');
  const family = c.kind === 'RecipeFamilies';
  // Recipe families are edited from the recipe list, one member at a time.
  const shownKind: Kind = family ? 'Recipes' : c.kind;
  // The recipe list of such a Host lists families: each is a Recipe whose members are the Agents.
  const kindName = (k: Kind) => t(k === 'Recipes' && families ? 'recipeFamilies' : kindLabels[k]);
  const [memberOf, setMemberOf] = useState<{ family: string; name: string }>();
  const member =
    family &&
    memberOf?.family === String(c.body?.Id ?? '') &&
    memberOf.name in { [ROOT]: 1, ...(object(c.body?.Branches) ? c.body.Branches : {}) }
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
  const [instancing, setInstancing] = useState<{ driver: string; name: string } | null>(null);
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
    const id = c.kind === 'Instances' ? c.body?.Id : undefined;
    if (typeof id !== 'string') return undefined;
    const saved = c.items.filter((item) => item.Id === id).map((item) => Number(item.Revision));
    return saved.length ? { Id: id, Revision: Math.max(...saved) } : undefined;
  })();
  const latestOf = (items: readonly Data[]) => [
    ...items
      .reduce((map, item) => {
        const id = String(item.Id);
        const top = map.get(id);
        if (!top || Number(item.Revision) > Number(top.Revision)) map.set(id, item);
        return map;
      }, new Map<string, Data>())
      .values(),
  ];
  // What the open instance's driver can serve, and the models already bound on the instance.
  const roster = ((): Roster | undefined => {
    if (!savedInstance || !c.catalog) return undefined;
    const saved = c.items.find(
      (item) => item.Id === savedInstance.Id && Number(item.Revision) === savedInstance.Revision,
    );
    const driverId = typeof saved?.Driver === 'string' ? saved.Driver : undefined;
    const driver = c.catalog.drivers.find((item) => item.Id === driverId);
    const on = (item: Data) => object(item.Instance) && item.Instance.Id === savedInstance.Id;
    const models = latestOf(c.catalog.configs.Bindings as Data[]);
    const services = latestOf(c.catalog.configs.CapabilityBindings as Data[]);
    return {
      driver,
      bound: [
        ...models.filter(on).map((item) => ({
          kind: 'Bindings' as const,
          Id: String(item.Id),
          Revision: Number(item.Revision),
          model: String(item.ProviderModel),
          tags: Array.isArray(item.Capabilities) ? item.Capabilities.map(String) : [],
          body: item,
        })),
        ...services.filter(on).map((item) => ({
          kind: 'CapabilityBindings' as const,
          Id: String(item.Id),
          Revision: Number(item.Revision),
          // A knowledge base is served by no model and goes by its own name.
          model: String(item.Model ?? item.Id),
          tags: object(item.Capability) ? [String(item.Capability.Id)] : [],
          body: item,
        })),
      ],
      names: new Set([...models, ...services].map((item) => String(item.Id))),
      definitions: latestOf(c.catalog.configs.Capabilities as Data[]),
      refresh: c.refreshCatalog,
      publish: (kind, body) => c.publishNew(kind, body),
      update: (kind, body, expected) => c.publishNew(kind, body, expected),
      catalog: c.catalog,
      ...(supports(api, 'ConfigDeletion')
        ? {
            disconnect: async (bound: Bound) => {
              await c.deleteConfig(bound.kind, bound.Id, bound.Revision);
            },
          }
        : {}),
    };
  })();
  function newInstance(driver = groups[0]?.group.Drivers[0] ?? '') {
    setInstancing({
      driver,
      name: '',
    });
  }
  function selectKind(kind: Kind) {
    edit(() =>
      scopeKinds.length ? setResearchKind(kind) : c.setKind(kind === 'Recipes' && families ? 'RecipeFamilies' : kind),
    );
  }
  useEffect(() => {
    if (focusPhone && c.store) selectKind('Recipes');
  }, [focusPhone, c.store]);
  function openMember(item: Data, name: string) {
    edit(() => {
      if (!(family && String(c.body?.Id) === String(item.Id))) c.open('RecipeFamilies', item);
    });
    setMemberOf({ family: String(item.Id), name });
  }
  let rows: SidebarRow[] | undefined;
  if (!research && shownKind === 'Recipes' && families && c.catalog) {
    const familyItems = latestOf(c.catalog.configs.RecipeFamilies as Data[]);
    const memberIds = new Set(familyItems.flatMap((item) => [String(item.Id), ...members(item).map((m) => m.label)]));
    rows = [];
    for (const item of familyItems) {
      const open = family && String(c.body?.Id) === String(item.Id);
      const shown: Data = open && c.body ? c.body : item;
      // The family name heads its members: the root first, then each branch by name.
      rows.push({
        key: `${String(item.Id)}\u0000family`,
        label: String(item.Id),
        lead: <FamilyAvatar family={shown} />,
        add: {
          label: t('recipeNewBranchTitle', { Family: String(item.Id) }),
          select: () => {
            if (!(family && String(c.body?.Id) === String(item.Id))) openMember(item, ROOT);
            setNaming({ family: String(item.Id), name: '' });
          },
        },
        items: members(shown).map((m) => ({
          key: m.label,
          label: memberName(m.name),
          lead: <FamilyAvatar family={shown} branch={m.name === ROOT ? undefined : m.name} />,
          ...(m.name === ROOT ? { badge: t('recipeFamilyRoot') } : {}),
          current: open && member === m.name,
          select: () => openMember(item, m.name),
        })),
      });
    }
    for (const item of latestOf(c.catalog.configs.Recipes as Data[]).filter((item) => !memberIds.has(String(item.Id))))
      rows.push({
        key: String(item.Id),
        label: String(item.Id),
        current: c.kind === 'Recipes' && String(c.body?.Id) === String(item.Id),
        select: () => edit(() => c.open('Recipes', item)),
      });
  }
  const entries = items;
  const canvas = c.kind === 'Workflows' && supports(api, 'WorkflowDraftCheck');
  // A kind without an open draft opens the latest revision of its first configuration.
  const first = items[0];
  const opening = !catalogOpen && !galleryOpen && !c.draft && c.store && first ? first : undefined;
  useEffect(() => {
    if (!opening) return;
    // Recipes of a Host with families open the first family at its root.
    if (c.kind === 'Recipes' && families) return c.setKind('RecipeFamilies');
    const latest = c.items
      .filter((item) => item.Id === opening.Id)
      .reduce((top, item) => (Number(item.Revision) > Number(top.Revision) ? item : top));
    c.select(latest);
  }, [opening]);
  useEffect(() => {
    if (c.notice) toast(t(c.notice));
  }, [c.notice]);
  const memberLabel = family && c.body ? `${String(c.body.Id ?? '')}@${member}` : undefined;
  const title = memberLabel ?? (c.body && typeof c.body.Id === 'string' && c.body.Id ? c.body.Id : t('configNew'));
  // The ID the draft was opened with: its versions stay listed while the text is edited, renamed or invalid.
  const openedId = (() => {
    try {
      const opened = c.draft?.base === undefined ? undefined : JSON.parse(c.draft.base);
      return object(opened) && opened.Id !== undefined ? opened.Id : c.body?.Id;
    } catch {
      return c.body?.Id;
    }
  })();
  const versions = openedId === undefined ? [] : c.items.filter((item) => item.Id === openedId);
  // A saved configuration keeps its ID; a different ID in its draft would be another configuration.
  const renamed =
    !!c.draft &&
    c.draft.expected !== '0' &&
    openedId !== undefined &&
    c.body?.Id !== undefined &&
    c.body.Id !== openedId;
  // Leaves the draft for the newest saved version.
  function abandon() {
    const latest = versions.reduce<Data | undefined>(
      (top, item) => (Number(item.Revision) > Number(top?.Revision ?? 0) ? item : top),
      undefined,
    );
    c.discard();
    if (latest) c.select(latest);
  }
  // The name each instance shows: that of its newest revision.
  const newestNames = new Map<string, { label: string; badge?: string }>();
  if (c.kind === 'Instances')
    for (const [id, item] of newestInstances(c.items)) newestNames.set(id, instanceName(item));
  // Whether the open draft differs from the version it was opened from.
  const edited = (() => {
    const draft = c.draft;
    if (!draft) return false;
    if (Object.keys(draft.buffers).length) return true;
    // A draft compares with the saved version it extends; a draft of a new object, with the text it was opened with.
    const saved = c.items.find((item) => item.Id === openedId && String(item.Revision) === draft.expected);
    const base = saved ? JSON.stringify({ ...saved, Revision: Number(saved.Revision) + 1 }) : draft.base;
    if (base === undefined) return true;
    try {
      return !equal(JSON.parse(draft.text), JSON.parse(base));
    } catch {
      return true;
    }
  })();
  // A draft opened from an older revision than the newest saved one.
  const newest = versions.reduce<Data | undefined>(
    (top, item) => (Number(item.Revision) > Number(top?.Revision ?? 0) ? item : top),
    undefined,
  );
  const stale =
    !!c.draft &&
    !c.draft.pending &&
    c.draft.expected !== '0' &&
    !!newest &&
    Number(newest.Revision) > Number(c.draft.expected);
  function openNewest() {
    if (!newest) return;
    c.discard();
    c.select(newest);
  }
  useEffect(() => {
    if (stale && !edited) openNewest();
  }, [stale, edited, newest?.Revision]);
  // A rename applies to the saved family, so the open draft must match its newest version.
  const savedFamily = family
    ? versions.reduce<Data | undefined>(
        (top, item) => (Number(item.Revision) > Number(top?.Revision ?? 0) ? item : top),
        undefined,
      )
    : undefined;
  const unsaved = !savedFamily || !c.body || !equal({ ...c.body, Revision: 0 }, { ...savedFamily, Revision: 0 });
  // A new instance gets an ID that never changes; the operator names it, and may rename it later.
  const instanceProblem = instancing
    ? instanceNameProblem(instancing.name, instancing.driver, c.catalog?.configs.Instances ?? [])
    : undefined;
  // The saved configuration the open draft deletes: a recipe family from its root, or a standalone item.
  // The parts of an instance other than its own settings save by themselves.
  const shownPart: InstancePart = savedInstance ? instancePart : 'settings';
  const saves = c.kind !== 'Instances' || shownPart === 'settings' || c.draft?.mode === 'json' || edited;
  const deletable = (() => {
    const id = c.body?.Id;
    if (typeof id !== 'string' || !supports(api, 'ConfigDeletion')) return undefined;
    if (family ? member !== ROOT : !DELETABLE.has(c.kind)) return undefined;
    const saved = versions.map((item) => Number(item.Revision));
    return saved.length ? { kind: c.kind, id, revision: Math.max(...saved) } : undefined;
  })();
  async function deleteOpen() {
    if (!deletable) return;
    const members = family && object(c.body?.Branches) ? Object.keys(c.body.Branches) : [];
    const name = c.kind === 'Instances' ? instanceText(deletable.id, c.items) : deletable.id;
    const question = family
      ? t('recipeFamilyDeleteConfirm', {
          Name: deletable.id,
          Members: [deletable.id, ...members.map((branch) => `${deletable.id}@${branch}`)].join(t('listSeparator')),
        })
      : c.kind === 'Instances'
        ? t('instanceDeleteConfirm', { Name: name })
        : t('configDeleteConfirm', { Kind: t(kindLabels[c.kind]), Name: name });
    if (!(await confirmAction(question, t('configDelete')))) return;
    try {
      await c.deleteConfig(deletable.kind, deletable.id, deletable.revision);
      if (backends) setOverview(true);
      setHistory(false);
      toast(t('configDeleted', { Name: name }));
    } catch (error) {
      const refused = inUseMessage(t, error, name);
      if (refused) toast(refused, 'bad');
      else report(error);
    }
  }
  async function deleteBranch() {
    // The family is saved at once without the branch, with any change still open in it.
    const question = edited
      ? t('recipeBranchDeleteEdited', { Name: member, Family: String(c.body?.Id ?? '') })
      : t('recipeBranchDeleteConfirm', { Name: member });
    if (!(await confirmAction(question, t('recipeBranchDelete')))) return;
    c.remove(['Branches', member]);
    setMemberOf(undefined);
    void c.publish();
  }
  function renameProblem(target: { family: string; branch?: string; name: string }) {
    if (target.branch) return c.body ? branchNameProblem(c.body, target.name) : 'recipeBranchNameInvalid';
    if (!BRANCH_NAME.test(target.name) || target.name.toLowerCase() === ROOT.toLowerCase())
      return 'recipeBranchNameInvalid';
    const taken = [
      ...((c.catalog?.configs.RecipeFamilies ?? []) as Data[]),
      ...((c.catalog?.configs.Recipes ?? []) as Data[]),
    ].some((item) => {
      const id = String(item.Id);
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
      kind: 'Recipes',
      body: { Id: memberLabel, ...edits.body },
      buffers: view.buffers,
      errors: view.errors,
      set: edits.set,
      remove: edits.remove,
      append: edits.append,
      buffer: (path, text, type) =>
        c.buffer([...(member === ROOT ? [ROOT] : ['Branches', member]), ...path], text, type),
    };
    changes = overrides(context.body, member);
    if (member !== ROOT) {
      const changed = changes.map((change) => change.path);
      memberContext.override = {
        // A field shows as one control even when the branch sets something inside it.
        at: (path) => changed.some((other) => path.every((key, i) => other[i] === key)),
        inherit: (path) => c.remove(['Branches', member, ...path]),
      };
    }
  }
  const recipeSchema = base('Recipes');
  const resolvedRecipe = memberContext
    ? boundRecipe(memberContext.catalog.configs, owner, memberContext.body)
    : undefined;
  const panels: Panel[] = [];
  if (context && c.kind === 'GlobalSettings')
    panels.push({
      key: 'reach',
      label: t('layerReach'),
      content: <GlobalReach context={context} owner={owner} workspaces={workspaces} />,
    });
  if (c.draft && c.kind === 'Workflows' && supports(api, 'WorkflowDraftCheck'))
    panels.push({
      key: 'check',
      label: t('workflowPanelCheck'),
      content: (
        <WorkflowCheck
          key={JSON.stringify([api.hostId, c.key, sessionProps.session])}
          inspectDraft={(draft) =>
            c.inspectDraft(draft, api.holds('Sessions:Read') && sessionProps.session ? sessionProps.session : undefined)
          }
          draft={c.draft}
          t={t}
          identity={c.key!}
          revisions={c.items}
        />
      ),
    });
  if (c.draft && canvas && c.store && c.catalog && supports(api, 'WorkflowTrials') && api.holds('Sessions:Read'))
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
          previewTrial={c.previewTrial}
          draft={c.draft}
          nodes={c.catalog.nodes ?? []}
        />
      ),
    });
  return (
    <main className="configuration">
      <Sidebar
        t={t}
        title={backends ? undefined : t(research ? 'researchTitle' : 'configuration')}
        add={
          backends
            ? undefined
            : {
                label: family ? t('recipeNewFamily') : t('configNew'),
                disabled: !c.store,
                select: () =>
                  family
                    ? setCreating('')
                    : c.kind === 'Instances'
                      ? newInstance()
                      : edit(() =>
                          c.create(
                            c.kind === 'UserSettings'
                              ? owner
                              : c.kind === 'WorkspaceSettings'
                                ? workspaces[0]
                                : undefined,
                          ),
                        ),
              }
        }
        picker={
          backends ? undefined : (
            <Select aria-label={t('kind')} value={shownKind} onChange={(e) => selectKind(e.target.value as Kind)}>
              {scopeKinds.length
                ? scopeKinds.map((k) => (
                    <option key={k} value={k}>
                      {kindName(k)}
                    </option>
                  ))
                : [
                    ...kindGroups
                      .filter((group) => layers || group.label !== 'inspectSettings')
                      .map((group) => (
                        <optgroup key={group.label} label={t(group.label)}>
                          {group.kinds.map((k) => (
                            <option key={k} value={k}>
                              {kindName(k)}
                            </option>
                          ))}
                        </optgroup>
                      )),
                    ...ungrouped.map((k) => (
                      <option key={k} value={k}>
                        {kindName(k)}
                      </option>
                    )),
                  ]}
            </Select>
          )
        }
        rows={
          rows ??
          latestItems([
            ...(backends
              ? [
                  {
                    key: '\u0000all',
                    id: '\u0000all',
                    label: t('instancesAll'),
                    current: galleryOpen,
                    select: () => setOverview(true),
                  },
                ]
              : []),
            ...(research && supported
              ? [
                  {
                    key: 'Research',
                    id: 'Research',
                    label: t('researchOverview'),
                    current: catalogOpen,
                    select: () => setOverview(true),
                  },
                ]
              : []),
            ...entries
              .map((item) => ({
                key: `${item.Id}:${item.Revision}`,
                id: String(item.Id),
                ...(c.kind === 'Instances' ? instanceName(item) : {}),
                revision: Number(item.Revision),
                current: !catalogOpen && !galleryOpen && c.isSelected(item),
                select: () => edit(() => c.select(item)),
              }))
              // Instances read by the name of their newest revision, so they are ordered by it, then by driver.
              .toSorted((a, b) => {
                if (c.kind !== 'Instances') return 0;
                const x = newestNames.get(a.id) ?? { label: a.id },
                  y = newestNames.get(b.id) ?? { label: b.id };
                return naturalOrder(x.label, y.label) || naturalOrder(x.badge ?? '', y.badge ?? '');
              }),
          ])
        }
      />
      {catalogOpen ? (
        <ResearchCatalog catalog={c.catalog?.research} refresh={c.refreshResearch} report={report} t={t} />
      ) : galleryOpen ? (
        <section className="config-editor">
          {c.catalog &&
            groups.map(({ label, group }) => (
              <section key={label} className="service-group" aria-label={t(label)}>
                <h3>
                  {t(label)} <small>{group.Items.length}</small>
                </h3>
                <InstanceGallery
                  api={api}
                  t={t}
                  instances={connections(group, latestOf(items)).toSorted((a, b) =>
                    naturalOrder(instanceText(a.Id, [a]), instanceText(b.Id, [b])),
                  )}
                  bindings={[
                    ...latestOf(c.catalog!.configs.Bindings as Data[]),
                    ...latestOf(c.catalog!.configs.CapabilityBindings as Data[]),
                  ]}
                  choose={(item) => edit(() => c.select(item))}
                  create={() => newInstance(group.Drivers[0])}
                />
              </section>
            ))}
        </section>
      ) : (
        <section className="config-editor" aria-label={t('draft')}>
          {!c.store ? (
            <p>{t('configStorage')}</p>
          ) : !c.draft ? (
            <Vacant icon="tune" label={t('configSelect')} />
          ) : (
            <>
              <header className="editor-head">
                <div className="editor-title">
                  {memberContext && (
                    <RecipeAppearance
                      key={`${c.key}@${member}`}
                      context={memberContext}
                      name={String(c.body?.Id ?? '')}
                    />
                  )}
                  <h2>
                    {family && c.body
                      ? String(c.body.Id ?? '')
                      : c.kind === 'Instances' && c.body?.Id
                        ? instanceName(c.body).label
                        : title}
                  </h2>
                  {family && c.body && <span className="tag">{memberName(member)}</span>}
                  {c.kind === 'Instances' && c.body?.Id ? (
                    <span className="tag">{instanceName(c.body).badge}</span>
                  ) : null}
                  {canvas && (
                    <div className="actions config-mode" role="group" aria-label={t('draft')}>
                      <button type="button" aria-pressed={c.draft.mode === 'form'} onClick={() => c.mode('form')}>
                        {t('configForm')}
                      </button>
                      <button type="button" aria-pressed={c.draft.mode === 'json'} onClick={() => c.mode('json')}>
                        {t('configJson')}
                      </button>
                      <button type="button" aria-pressed={c.draft.mode === 'canvas'} onClick={() => c.mode('canvas')}>
                        {t('workflowCanvas')}
                      </button>
                    </div>
                  )}
                  {edited && <span className="tag wait">{t('configUnsaved')}</span>}
                </div>
                <EditorActions
                  t={t}
                  items={[
                    family &&
                      !!c.body &&
                      supports(api, 'RecipeRename') && {
                        label: t('recipeRename'),
                        icon: 'write',
                        disabled: c.busy || !!c.draft.pending,
                        select: () => {
                          const id = String(c.body?.Id ?? '');
                          setRenaming(
                            member === ROOT ? { family: id, name: id } : { family: id, branch: member, name: member },
                          );
                        },
                      },
                    versions.length > 0 && {
                      label: t('configVersions'),
                      icon: 'clock',
                      select: () => setHistory(!history),
                    },
                    !canvas &&
                      (c.draft.mode === 'json'
                        ? { label: t('configForm'), icon: 'list', disabled: !c.body, select: () => c.mode('form') }
                        : { label: t('configJson'), icon: 'code', select: () => c.mode('json') }),
                    edited &&
                      versions.length > 0 && {
                        label: t('configDiscard'),
                        icon: 'undo',
                        disabled: c.busy || !!c.draft.pending,
                        select: abandon,
                      },
                    family &&
                      member !== ROOT && {
                        label: t('recipeBranchDelete'),
                        icon: 'trash',
                        danger: true,
                        disabled: c.busy || !!c.draft.pending,
                        select: () => void deleteBranch(),
                      },
                    !!deletable && {
                      label: t('configDelete'),
                      icon: 'trash',
                      danger: true,
                      disabled: c.busy || !!c.draft.pending,
                      select: () => void deleteOpen(),
                    },
                  ]}
                  save={
                    saves
                      ? {
                          disabled:
                            c.busy ||
                            !!c.draft.pending ||
                            c.errors.length > 0 ||
                            !!c.parseError ||
                            renamed ||
                            (!edited && c.draft.expected !== '0'),
                          select: () => void c.publish(),
                        }
                      : undefined
                  }
                />
              </header>
              {stale && edited && !c.conflict && newest && (
                <aside className="banner wait" role="status">
                  <p>{t('configNewerSaved', { Revision: String(newest.Revision), Expected: c.draft.expected })}</p>
                  <button type="button" disabled={c.busy} onClick={() => void c.rebase()}>
                    {t('rebaseDraft')}
                  </button>
                  <button type="button" disabled={c.busy} onClick={openNewest}>
                    {t('configUseNewest', { Revision: String(newest.Revision) })}
                  </button>
                </aside>
              )}
              {c.conflict && (
                <aside className="banner wait" role="status">
                  <p>{t('revisionConflict', { Target: c.conflict })}</p>
                  {!renamed && (
                    <button type="button" disabled={c.busy} onClick={() => void c.rebase()}>
                      {t('rebaseDraft')}
                    </button>
                  )}
                  <button type="button" disabled={c.busy} onClick={abandon}>
                    {t('configDiscard')}
                  </button>
                </aside>
              )}
              {renamed && (
                <aside className="banner bad" role="status">
                  <p>{t('configIdFixed', { Id: String(openedId) })}</p>
                  <button type="button" disabled={c.busy} onClick={() => c.set(['Id'], openedId)}>
                    {t('configRestoreId', { Id: String(openedId) })}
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
                  <p>{t('configInvalidFields', { Paths: c.errors.map((p) => p.join('.') || 'JSON').join(', ') })}</p>
                </aside>
              )}
              <div
                className={
                  (panels.length && c.draft.mode !== 'canvas') || history ? 'editor-body with-side' : 'editor-body'
                }
              >
                <fieldset
                  className={c.kind === 'Instances' ? 'config-controls instance-view' : 'config-controls'}
                  disabled={c.busy}
                >
                  {c.draft.mode === 'json' ? (
                    <JsonDraft
                      key={c.key}
                      stored={c.draft.text}
                      opened={c.draft.base ?? c.draft.text}
                      change={c.text}
                      label={title}
                      invalid={!!c.parseError}
                      t={t}
                    />
                  ) : c.parseError || !c.body ? (
                    <p className="banner bad">{t('configInput')}</p>
                  ) : !context ? (
                    <Waiting t={t} />
                  ) : c.draft.mode === 'canvas' && canvas ? (
                    <WorkflowCanvas
                      key={c.key}
                      context={context}
                      layout={c.draft.layout ?? {}}
                      move={c.move}
                      panels={panels}
                    />
                  ) : memberContext ? (
                    <RecipeEditor
                      focusPhone={focusPhone}
                      resolved={resolvedRecipe ?? memberContext.body}
                      context={memberContext}
                      owner={owner}
                      workspaces={workspaces}
                      schema={recipeSchema}
                      t={t}
                      map={
                        <CompositionMap
                          api={api}
                          t={t}
                          recipe={resolvedRecipe ?? memberContext.body}
                          configs={{
                            ...memberContext.catalog.configs,
                            ToolDefinitions: memberContext.catalog.tools ?? [],
                            Routes: memberContext.catalog.routes ?? [],
                          }}
                          open={(ref) => {
                            const kind = ref.kind as Kind;
                            const item = latestOf((c.catalog?.configs[kind] ?? []) as Data[]).find(
                              (x) => x.Id === ref.id,
                            );
                            if (item && !isResearch(kind) && !isBackend(kind)) c.open(kind, item);
                          }}
                        />
                      }
                    />
                  ) : (
                    <>
                      {c.kind === 'Instances' ? (
                        (() => {
                          // The driver, the API key and the connection read as one row of indicators.
                          const tiles = (
                            <>
                              <ModelRecipeGuide context={context} tiles />
                              <ApiKey
                                api={api}
                                t={t}
                                report={report}
                                instance={String(context.body.Id ?? '')}
                                secretRef={
                                  typeof context.body.SecretRef === 'string' ? context.body.SecretRef : undefined
                                }
                                use={(reference) => c.set(['SecretRef'], reference)}
                                tile
                              />
                            </>
                          );
                          const parts = savedInstance && (
                            <Segments
                              label={t('instance')}
                              items={[
                                ['models', t('instanceModels')],
                                ['settings', t('inspectSettings')],
                                ['policy', t('gatewayInstancePolicies')],
                                ['prices', t('instancePrices')],
                              ]}
                              value={shownPart}
                              choose={setInstancePart}
                            />
                          );
                          return instanceStatus && savedInstance ? (
                            instanceStatus(savedInstance, { roster, tiles, parts, models: shownPart === 'models' })
                          ) : (
                            <dl className="health-indicators instance-facts">{tiles}</dl>
                          );
                        })()
                      ) : (
                        <ModelRecipeGuide context={context} />
                      )}
                      {(c.kind !== 'Instances' || shownPart === 'settings') &&
                        (() => {
                          const fields = (
                            <Fields
                              key={c.key}
                              schema={c.schema.schema}
                              root={c.schema.root}
                              context={context}
                              omit={
                                c.kind === 'GlobalSettings'
                                  ? ['Id', 'ProjectFiles', 'Without']
                                  : c.kind === 'WorkspaceSettings'
                                    ? ['Id', 'ProjectFiles']
                                    : c.kind === 'UserSettings'
                                      ? ['Permissions', 'ProjectFiles']
                                      : c.kind === 'Prompts'
                                        ? ['Variants', 'Content', 'Variables']
                                        : c.kind === 'Instances'
                                          ? ['SecretRef', 'Id', ...(savedInstance ? ['Driver'] : [])]
                                          : c.kind === 'Recipes'
                                            ? ['ModelBindings', 'ModelRoutes']
                                            : []
                              }
                            />
                          );
                          if (c.kind === 'WorkspaceSettings')
                            return (
                              <>
                                <label>
                                  {t('workspace')}
                                  <Select
                                    value={String(context.body.Id ?? '')}
                                    onChange={(event) => context.set(['Id'], event.target.value)}
                                  >
                                    <option value="" disabled>
                                      —
                                    </option>
                                    {workspaces.map((place) => (
                                      <option key={place} value={place}>
                                        {place}
                                      </option>
                                    ))}
                                  </Select>
                                </label>
                                <ProjectFiles context={context} />
                                {fields}
                              </>
                            );
                          // A saved prompt shows its ID in the title; a new one asks for it before the text.
                          return c.kind === 'Prompts' ? (
                            <>
                              {!versions.length && fields}
                              <PromptBodies key={`${c.key}\u0000bodies`} context={context} />
                            </>
                          ) : (
                            fields
                          );
                        })()}
                      {(shownPart === 'policy' || shownPart === 'prices') &&
                        c.kind === 'Instances' &&
                        instanceSettings &&
                        savedInstance &&
                        c.catalog &&
                        instanceSettings(savedInstance, shownPart, c.catalog)}
                    </>
                  )}
                </fieldset>
                {history ? (
                  <History
                    versions={versions}
                    inspect={
                      c.kind === 'Prompts'
                        ? (version) => (
                            <PromptHistory
                              key={Number(version.Revision)}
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
                      toast(t('historyRestored', { Revision: String(version.Revision) }));
                    }}
                    edited={edited}
                    discard={() => {
                      const latest = versions.reduce((top, item) =>
                        Number(item.Revision) > Number(top.Revision) ? item : top,
                      );
                      c.discard();
                      c.select(latest);
                      toast(t('historyReverted', { Revision: String(latest.Revision) }));
                    }}
                    close={() => setHistory(false)}
                    t={t}
                  />
                ) : (
                  panels.length > 0 &&
                  (c.draft.mode !== 'canvas' || !context) && (
                    <SidePanel
                      panels={panels}
                      label={c.kind === 'GlobalSettings' ? t('layerReach') : t('workflowInspector')}
                    />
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
              c.set(['Branches', naming.name], {});
              setMemberOf({ family: naming.family, name: naming.name });
            }}
          >
            <h3>{t('recipeNewBranchTitle', { Family: naming.family })}</h3>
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
                : t('recipeBranchHint', { Family: naming.family })}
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
              const { driver, name } = instancing;
              setInstancePart('settings');
              edit(() => c.create(randomId(), { Driver: driver, DisplayName: name }));
            }}
          >
            <h3>{t('instanceNew')}</h3>
            <label>
              {t('instanceLabel')}
              <input
                value={instancing.name}
                autoFocus
                maxLength={64}
                onChange={(event) => setInstancing({ ...instancing, name: event.target.value })}
                aria-invalid={!!instancing.name && !!instanceProblem}
              />
            </label>
            <label>
              {t('instanceDriver')}
              <Select
                value={instancing.driver}
                onChange={(event) => setInstancing({ ...instancing, driver: event.target.value })}
              >
                {groups.map(({ label, group }) => (
                  <optgroup key={label} label={t(label)}>
                    {group.Drivers.map((id) => (
                      <option key={id} value={id}>
                        {driverName(id)}
                      </option>
                    ))}
                  </optgroup>
                ))}
              </Select>
            </label>
            {instancing.name && instanceProblem && (
              <p className="muted">
                {instanceProblem === 'instanceTaken'
                  ? t('instanceTaken', { Name: instancing.name, Driver: driverName(instancing.driver) })
                  : t('instanceLabelInvalid')}
              </p>
            )}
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
                  Family: target.family,
                  ...(target.branch ? { Branch: target.branch } : {}),
                  Name: target.name,
                  ExpectedRevision: Number(savedFamily.Revision),
                });
                setMemberOf({ family: String(result.Id), name: target.branch ? target.name : member });
                setRenaming(null);
                toast(t('recipeRenamed', { Name: target.branch ? `${target.family}@${target.name}` : target.name }));
              } catch (error) {
                report(error);
              }
            }}
          >
            <h3>
              {renaming.branch
                ? t('recipeRenameBranchTitle', { Family: renaming.family, Branch: renaming.branch })
                : t('recipeRenameFamilyTitle', { Family: renaming.family })}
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
                    : t('recipeRenameFamilyHint', { Family: renaming.family })}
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

/**
 * The JSON of a draft as the operator types it: the text is never reformatted while it is edited.
 * The stored draft carries the revision of the version it was opened from; the panel leaves it out.
 */
function JsonDraft({
  stored,
  opened,
  change,
  label,
  invalid,
  t,
}: {
  stored: string;
  opened: string;
  change: (text: string) => void;
  label: string;
  invalid: boolean;
  t: Translate;
}) {
  const [shown, setShown] = useState(() => ({ stored, text: withoutRevision(stored) }));
  // A change made elsewhere, such as restoring a version, replaces the typed text.
  const text = shown.stored === stored ? shown.text : withoutRevision(stored);
  if (shown.stored !== stored) setShown({ stored: stored, text });
  return (
    <CodeEditor
      className="config-raw"
      label={label}
      value={text}
      onChange={(typed) => {
        const next = withRevision(typed, opened);
        setShown({ stored: next, text: typed });
        change(next);
      }}
      rows={24}
      invalid={invalid}
      t={t}
    />
  );
}
