import type { PromptSnapshot, SessionSnapshot, SessionView } from '@armillary/protocol';
import { Fact, Group } from '../inspector/parts.tsx';

/** Model parameters one layer sets. */
export function Controls({ value, label }: { value?: SessionView['Controls']; label: string }) {
  const entries = Object.entries(value ?? {});
  if (!entries.length) return null;
  return (
    <Group label={label}>
      {entries.map(([name, field]) => (
        <Fact key={name} label={name}>
          <code>{JSON.stringify(field)}</code>
        </Fact>
      ))}
    </Group>
  );
}

/** Every prompt a configuration keeps, by what it serves. */
export function frozenPrompts(config: SessionSnapshot): Array<readonly [string, PromptSnapshot]> {
  return [
    ...Object.entries(config.Prompts),
    ...Object.entries(config.ModelSelectors ?? {}).map(
      ([key, selector]) => [`${key}/candidateSelection`, selector.Prompt] as const,
    ),
    ...Object.entries(config.AgentDefinitions ?? {}).flatMap(([alias, agent]) => [
      ...(agent.Prompt ? [[alias, agent.Prompt] as const] : []),
      ...(agent.SourceMemoryPrompt ? [[`${alias}/sourceMemory`, agent.SourceMemoryPrompt] as const] : []),
    ]),
  ];
}
