import type {
  GatewayRouteSnapshot,
  NativeToolPermission,
  PromptBinding,
  PromptSnapshot,
  ResolvedModel,
  SessionSnapshot,
  ToolDefinition,
  VersionRef,
} from '@armillary/protocol';

export interface FrozenAgent {
  reference: VersionRef;
  model: ResolvedModel;
  route?: GatewayRouteSnapshot;
  prompts: ReadonlyArray<{ purpose: string; binding: PromptBinding; saved?: PromptSnapshot }>;
  tools: ReadonlyArray<{ name: string; definition?: ToolDefinition; approval: boolean }>;
  nativeTools: readonly NativeToolPermission[];
  skills: Readonly<Record<string, VersionRef>>;
  delegates: readonly string[];
}

export function frozenVersion(reference: VersionRef): string {
  return `${reference.id}@${reference.revision}`;
}

export function frozenComposition(snapshot: SessionSnapshot) {
  const { recipe } = snapshot;
  const roles = new Map(Object.entries(recipe.agents?.bindings ?? {}));
  const definitions = new Map(Object.entries(snapshot.agentDefinitions ?? {}));
  const toolDefinitions = new Map(snapshot.toolDefinitions.map((definition) => [definition.name, definition]));
  const approval = new Set(recipe.permissions.requireApproval);
  const tools = (names: readonly string[]) =>
    names.map((name) => ({ name, definition: toolDefinitions.get(name), approval: approval.has(name) }));
  const route = (binding: VersionRef) => snapshot.gatewayRoutes?.[frozenVersion(binding)];
  const primary: FrozenAgent = {
    reference: recipe,
    model: { binding: snapshot.binding, instance: snapshot.instance },
    route: route(snapshot.binding),
    prompts: Object.entries(recipe.prompts).map(([purpose, binding]) => ({
      purpose,
      binding,
      saved: Object.hasOwn(snapshot.prompts, purpose) ? snapshot.prompts[purpose] : undefined,
    })),
    tools: tools(recipe.permissions.allowedTools),
    nativeTools: recipe.permissions.nativeTools ?? [],
    skills: recipe.skillBindings ?? {},
    delegates: [...roles.keys()],
  };
  const children = new Map<string, { reference: VersionRef; agent?: FrozenAgent }>();
  for (const [alias, reference] of roles) {
    const resolved = definitions.get(alias);
    if (!resolved) {
      children.set(alias, { reference });
      continue;
    }
    const { definition, model, prompt, sourceMemoryPrompt } = resolved;
    children.set(alias, {
      reference,
      agent: {
        reference,
        model,
        route: route(model.binding),
        prompts: [
          { purpose: 'system', binding: definition.prompt, saved: prompt },
          ...(definition.sourceMemoryPrompt
            ? [{ purpose: 'sourceMemory', binding: definition.sourceMemoryPrompt, saved: sourceMemoryPrompt }]
            : []),
        ],
        tools: tools(definition.tools),
        nativeTools: definition.nativeTools ?? [],
        skills: {},
        delegates: definition.delegates.filter((delegate) => roles.has(delegate)),
      },
    });
  }
  return { primary, children };
}
