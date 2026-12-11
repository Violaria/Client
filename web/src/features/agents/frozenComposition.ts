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

export interface FrozenAgent {
  reference: ConfigRef;
  model: ResolvedModel;
  route?: GatewayRouteSnapshot;
  prompts: ReadonlyArray<{ purpose: string; binding: PromptBinding; saved?: PromptSnapshot }>;
  tools: ReadonlyArray<{ name: string; definition?: ToolDefinition; approval: boolean }>;
  nativeTools: readonly NativeToolPermission[];
  skills: Readonly<Record<string, ConfigRef>>;
  delegates: readonly string[];
}

export function frozenVersion(reference: ConfigRef): string {
  return `${reference.Id}@${reference.Revision}`;
}

export function frozenComposition(snapshot: SessionSnapshot) {
  const { Recipe: recipe } = snapshot;
  const roles = new Map(Object.entries(recipe.Agents?.Bindings ?? {}));
  const definitions = new Map(Object.entries(snapshot.AgentDefinitions ?? {}));
  const toolDefinitions = new Map(snapshot.ToolDefinitions.map((definition) => [definition.Name, definition]));
  const approval = new Set(recipe.Permissions.RequireApproval);
  const tools = (names: readonly string[]) =>
    names.map((name) => ({ name, definition: toolDefinitions.get(name), approval: approval.has(name) }));
  const route = (binding: ConfigRef) => snapshot.GatewayRoutes?.[frozenVersion(binding)];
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
    skills: recipe.SkillBindings ?? {},
    delegates: [...roles.keys()],
  };
  const children = new Map<string, { reference: ConfigRef; agent?: FrozenAgent }>();
  for (const [alias, reference] of roles) {
    const resolved = definitions.get(alias);
    if (!resolved) {
      children.set(alias, { reference });
      continue;
    }
    const { Definition: definition, Model: model, Prompt: prompt, SourceMemoryPrompt: sourceMemoryPrompt } = resolved;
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
        tools: tools(definition.Tools),
        nativeTools: definition.NativeTools ?? [],
        skills: {},
        delegates: definition.Delegates.filter((delegate) => roles.has(delegate)),
      },
    });
  }
  return { primary, children };
}
