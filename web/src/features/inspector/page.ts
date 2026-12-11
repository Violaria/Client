import type { Message, RunView } from '@armillary/protocol';
import type { IconName } from '../../app/Menu.tsx';

/** The areas of the inspector, in the order their tabs appear. */
export const areas = ['overview', 'work', 'changes', 'history', 'settings'] as const;
export type Area = (typeof areas)[number];
export const areaIcons = {
  overview: 'gauge',
  work: 'list',
  changes: 'file',
  history: 'clock',
  settings: 'tune',
} as const satisfies Record<Area, IconName>;
export const areaLabels = {
  overview: 'inspectOverview',
  work: 'inspectWork',
  changes: 'inspectChanges',
  history: 'inspectHistory',
  settings: 'inspectSettings',
} as const satisfies Record<Area, string>;

/** One object opened from an area, over the area. */
export type Page =
  | { kind: 'message'; message: Message }
  | { kind: 'runs' | 'compaction' | 'memory' | 'capabilities' | 'import' }
  | { kind: 'run'; run: RunView }
  | { kind: 'prompts' | 'parts'; run?: RunView }
  | { kind: 'job' | 'agent' | 'cron'; id: string; title: string };
