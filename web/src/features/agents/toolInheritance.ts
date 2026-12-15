import {
  DelegationTools,
  type ToolDefinition,
  type NativeToolPermission,
  type ToolInheritance,
} from '@armillary/protocol';

const delegation = new Set<string>(DelegationTools);

/** Project the permissions of one parent. Only definitions available to that parent can travel. */
export function inheritedTools<Skill>(
  policy: ToolInheritance,
  delegates: readonly string[],
  definitions: readonly ToolDefinition[],
  allowed: readonly string[],
  nativeTools: readonly NativeToolPermission[],
  skills: Readonly<Record<string, Skill>>,
) {
  const exclude = new Set(policy.Exclude);
  const available = new Set(definitions.filter((tool) => tool.Attributes.Scope !== 'Main').map((tool) => tool.Name));
  return {
    names: allowed.filter(
      (name) => available.has(name) && !exclude.has(name) && (delegates.length > 0 || !delegation.has(name)),
    ),
    nativeTools: nativeTools.filter((grant) => !exclude.has(grant.Tool)),
    skills: Object.fromEntries(Object.entries(skills).filter(([alias]) => !exclude.has(alias))),
  };
}
