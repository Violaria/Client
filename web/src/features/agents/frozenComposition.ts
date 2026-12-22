import { inheritedTools } from './toolInheritance.ts';
import type {
  GatewayRouteSnapshot,
  NativeToolPermission,
  PromptBinding,
  PromptSnapshot,
  ResolvedModel,
  SessionSnapshot,
  ToolDefinition,
  ConfigRef,
} from '@armillary/protocol';

/** A configuration as a snapshot froze it: its ID and, when the snapshot recorded it, its revision. */
export interface Frozen {
  Id: string;
  Revision?: number;
}

export interface FrozenAgent {
  reference: Frozen;
  model: ResolvedModel;
  route?: GatewayRouteSnapshot;
  prompts: ReadonlyArray<{ purpose: string; binding: PromptBinding; saved?: PromptSnapshot }>;
  tools: ReadonlyArray<{ name: string; definition?: ToolDefinition; approval: boolean }>;
  nativeTools: readonly NativeToolPermission[];
  skills: Readonly<Record<string, Frozen>>;
  delegates: readonly string[];
}

export function frozenVersion(reference: Frozen): string {
  return reference.Revision === undefined ? reference.Id : `${reference.Id}@${reference.Revision}`;
}

/** Where a frozen prompt comes from: the Prompt it references, or its parts in order. */
export function promptSource(prompt: PromptSnapshot): string {
  if (prompt.Reference) return frozenVersion(prompt.Reference);
  return (prompt.Parts ?? [])
    .map((part) => (part.Prompt ? frozenVersion(part.Prompt) : (part.Document?.Path ?? '')))
    .join(' + ');
}

/** A reference of a snapshot's configurations with the revision the snapshot recorded for it. */
export function frozen(snapshot: SessionSnapshot, kind: string, reference: ConfigRef): Frozen {
  return { Id: reference.Id, Revision: snapshot.ConfigurationRevisions?.[kind]?.[reference.Id] };
}

export function frozenComposition(snapshot: SessionSnapshot) {
  const { Recipe: recipe } = snapshot;
  const roles = new Map(Object.entries(recipe.Agents?.Bindings ?? {}));
  const definitions = new Map(Object.entries(snapshot.AgentDefinitions ?? {}));
  const toolDefinitions = new Map(snapshot.ToolDefinitions.map((definition) => [definition.Name, definition]));
  const approval = new Set(recipe.Permissions.RequireApproval);
  const tools = (names: readonly string[]) =>
    names.map((name) => ({ name, definition: toolDefinitions.get(name), approval: approval.has(name) }));
  const route = (binding: Frozen) => snapshot.GatewayRoutes?.[frozenVersion(binding)];
  const primary: FrozenAgent = {
    reference: recipe,
    model: { Binding: snapshot.Binding, Instance: snapshot.Instance },
    route: route(snapshot.Binding),
    prompts: Object.entries(recipe.Prompts).map(([purpose, binding]) => ({
      purpose,
      binding,
      saved: Object.hasOwn(snapshot.Prompts, purpose) ? snapshot.Prompts[purpose] : undefined,
    })),
    tools: tools(recipe.Permissions.AllowedTools),
    nativeTools: recipe.Permissions.NativeTools ?? [],
    skills: Object.fromEntries(
      Object.entries(recipe.SkillBindings ?? {}).map(([alias, reference]) => [
        alias,
        frozen(snapshot, 'Skills', reference),
      ]),
    ),
    delegates: [...roles.keys()],
  };
  const children = new Map<string, { reference: Frozen; agent?: FrozenAgent }>();
  for (const [alias, role] of roles) {
    const reference = frozen(snapshot, 'Agents', role);
    const resolved = definitions.get(alias);
    if (!resolved) {
      children.set(alias, { reference });
      continue;
    }
    const { Definition: definition, Model: model, Prompt: prompt, SourceMemoryPrompt: sourceMemoryPrompt } = resolved;
    const inherited = definition.InheritTools
      ? inheritedTools(
          definition.InheritTools,
          definition.Delegates,
          snapshot.ToolDefinitions,
          recipe.Permissions.AllowedTools,
          primary.nativeTools,
          primary.skills,
        )
      : undefined;
    children.set(alias, {
      reference,
      agent: {
        reference,
        model,
        route: route(model.Binding),
        prompts: [
          { purpose: 'System', binding: definition.Prompt, saved: prompt },
          ...(definition.SourceMemoryPrompt
            ? [{ purpose: 'sourceMemory', binding: definition.SourceMemoryPrompt, saved: sourceMemoryPrompt }]
            : []),
        ],
        tools: tools(inherited?.names ?? definition.Tools),
        nativeTools: inherited?.nativeTools ?? definition.NativeTools ?? [],
        skills:
          inherited?.skills ??
          Object.fromEntries(
            (definition.SkillAliases ?? [])
              .filter((alias) => Object.hasOwn(primary.skills, alias))
              .map((alias) => [alias, primary.skills[alias]!]),
          ),
        delegates: definition.Delegates.filter((delegate) => roles.has(delegate)),
      },
    });
  }
  return { primary, children };
}
