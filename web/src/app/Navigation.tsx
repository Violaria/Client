import { useEffect, useRef } from 'react';
import { Api, supports } from '../api.ts';
import type { Translate } from '../l10n.ts';
import type { Tab } from './useController.ts';
import { sandboxesShown } from '../features/sandboxes/Sandboxes.tsx';

const groups = [
  { label: 'workbenchToolbar', tabs: ['hosts', 'sessions', 'devices', 'phones', 'sandboxes', 'memory'] },
  { label: 'hostService', tabs: ['gateway', 'models', 'mcp', 'hooks', 'permissions', 'research', 'knowledge', 'mail'] },
  { label: 'configuration', tabs: ['configuration', 'triggers', 'access', 'stage'] },
] as const;

const labels = {
  hosts: 'hostTitle',
  sessions: 'sessions',
  devices: 'deviceNoun',
  phones: 'phoneNoun',
  sandboxes: 'sandboxTitle',
  memory: 'recallTitle',
  models: 'modelsTitle',
  gateway: 'gatewayTitle',
  mcp: 'mcpTitle',
  hooks: 'hookTitle',
  permissions: 'permissionRuleTitle',
  research: 'researchTitle',
  knowledge: 'knowledgeTitle',
  mail: 'mailTitle',
  configuration: 'configuration',
  triggers: 'triggers',
  access: 'accessTitle',
  stage: 'stageTitle',
} as const;

const symbols: Record<Tab, string> = {
  hosts: 'M3 4h14v5H3z M3 12h14v5H3z M5 6.5h2 M5 14.5h2',
  sessions: 'M3 3h14v11H8l-5 3z M6 7h8 M6 10h5',
  phones: 'M6 2h8q1.5 0 1.5 1.5v13q0 1.5-1.5 1.5H6q-1.5 0-1.5-1.5v-13Q4.5 2 6 2z M8 4h4 M9 15.5h2',
  devices: 'M3 4.5h14v9H3z M7 16.5h6 M10 13.5v3',
  sandboxes: 'M2.5 11.5h15v5h-15z M6 11.5V6.25L10 4l4 2.25v5.25 M6 6.25L10 8.5l4-2.25 M10 8.5v3',
  memory: 'M3 4q4-2 7 1 3-3 7-1v12q-4-2-7 1-3-3-7-1z M10 5v12',
  models: 'M10 2l7 4v8l-7 4-7-4V6z M3 6l7 4 7-4 M10 10v8',
  gateway: 'M3 10h4c4 0 2-6 7-6h3 M7 10c4 0 2 6 7 6h3 M14 2l3 2-3 2 M14 14l3 2-3 2',
  mcp: 'M6 3v4m7-4v4 M4 7h11v2a5.5 5.5 0 0 1-11 0z M9.5 15v3',
  permissions: 'M10 2l7 3v5q0 5-7 8-7-3-7-8V5z M7 10l2 2 4-4',
  hooks: 'M11 2a2 2 0 1 1 0 4 2 2 0 0 1 0-4z M11 6v7a4 4 0 0 1-8 0v-2 M1 13l2-2 2 2',
  knowledge: 'M4 4a2 2 0 0 1 2-2h10v16H6a2 2 0 0 1-2-2z M4 16a2 2 0 0 1 2-2h10 M8 6h5',
  research: 'M14 8a6 6 0 1 1-12 0 6 6 0 0 1 12 0z M13 13l5 5',
  mail: 'M2.5 4.5h15v11h-15z M2.5 5l7.5 6 7.5-6',
  configuration: 'M3 5h5m4 0h5 M3 10h9m4 0h1 M3 15h2m4 0h8 M8 3v4 M13 8v4 M6 13v4',
  triggers: 'M11 2L4 11h5l-1 7 8-10h-6z',
  access: 'M10 2l7 3v5q0 4-7 8-7-4-7-8V5z M7 10l2 2 4-5',
  stage: 'M2 16h16 M3 13l4-5 5 6 M12 11l2-2 3 4 M14 2v4 M12 4h4',
};

export function tabFromLocation(): Tab {
  const params = new URLSearchParams(location.search),
    value = params.get('tab');
  // Earlier links opened the research catalog as a configuration view.
  if (value === 'configuration' && params.get('view') === 'research') return 'research';
  return value && Object.hasOwn(labels, value) ? (value as Tab) : 'sessions';
}

function availableTabs(api: Api): Record<Tab, boolean> {
  return {
    hosts: true,
    sessions: api.holds('Sessions:Read'),
    phones: true,
    devices: supports(api, 'FolderWorkspaces') && api.holds('Sessions:Read'),
    sandboxes: sandboxesShown(api),
    memory: api.holds('Memory:Read'),
    models: api.holds('Models:Read'),
    configuration: api.holds('Configuration:Read'),
    triggers: api.holds('Triggers:Read'),
    access: true,
    gateway: supports(api, 'ModelGatewayManagement') && api.holds('Gateway:Read'),
    mcp: supports(api, 'McpTools') && api.holds('Configuration:Read'),
    permissions: supports(api, 'PermissionRules') && api.holds('Sessions:Read'),
    hooks: supports(api, 'AgentHooks') && api.holds('Configuration:Read'),
    research: supports(api, 'ResearchProviders') && api.holds('Configuration:Read'),
    knowledge: supports(api, 'ModelGatewayManagement') && api.holds('Configuration:Read') && api.holds('Gateway:Read'),
    mail: supports(api, 'ModelGatewayManagement') && api.holds('Configuration:Read') && api.holds('Gateway:Read'),
    stage: supports(api, 'StageSettings') && api.holds('Configuration:Read'),
  };
}

export function activeTab(api: Api, tab: Tab): Tab {
  const available = availableTabs(api);
  if (available[tab]) return tab;
  return available.sessions ? 'sessions' : available.models ? 'models' : 'access';
}

export function Navigation({ api, tab, select, t }: { api: Api; tab: Tab; select: (tab: Tab) => void; t: Translate }) {
  const rail = useRef<HTMLElement>(null);
  useEffect(() => {
    const strip = rail.current;
    const item = strip?.querySelector<HTMLElement>('[aria-current="page"]');
    if (!strip || !item) return;
    const reveal = () => {
      const bounds = strip.getBoundingClientRect();
      const current = item.getBoundingClientRect();
      if (current.left < bounds.left) strip.scrollLeft += current.left - bounds.left;
      else if (current.right > bounds.right) strip.scrollLeft += current.right - bounds.right;
    };
    reveal();
    const observer = new ResizeObserver(reveal);
    observer.observe(strip);
    observer.observe(item);
    return () => observer.disconnect();
  }, [tab]);
  const available = availableTabs(api);
  return (
    <nav ref={rail} className="rail" aria-label={t('workbenchToolbar')}>
      {groups.map((group) => {
        const items = group.tabs.filter((item) => available[item]);
        return items.length ? (
          <div className="nav-group" key={group.label}>
            {items.map((item) => (
              <button key={item} aria-current={item === tab ? 'page' : undefined} onClick={() => select(item)}>
                <svg viewBox="0 0 20 20" aria-hidden="true">
                  <path d={symbols[item]} />
                </svg>
                {t(labels[item])}
              </button>
            ))}
          </div>
        ) : null;
      })}
    </nav>
  );
}
