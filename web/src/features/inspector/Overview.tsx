import { FrozenLayers } from '../configuration/LayerDetails.tsx';
import { useEffect, useState } from 'react';
import type { RunView, SessionSnapshot } from '@armillary/protocol';
import { Menu } from '../../app/Menu.tsx';
import type { Api } from '../../api.ts';
import { supports } from '../../api.ts';
import { formatDate, type Translate } from '../../l10n.ts';
import type { Snapshot } from '../../protocol.ts';
import { frozenVersion, promptSource } from '../agents/frozenComposition.ts';
import { CompositionGraph } from '../agents/CompositionGraph.tsx';
import { instanceText } from '../configuration/instanceName.ts';
import { Controls, frozenPrompts } from '../conversation/ConfigurationSnapshot.tsx';
import { FrozenPrompt } from '../conversation/PromptSnapshot.tsx';
import { readRunSnapshot } from '../conversation/snapshotClient.ts';
import { place } from '../folders/folders.ts';
import { CompactForm, ContextCard } from './ContextCard.tsx';
import type { Page } from './page.ts';
import { Distance, Fact, Group, Identifier, OpenRow, StateDot, StateTag } from './parts.tsx';

interface Shared {
  api: Api;
  t: Translate;
  report: (error: unknown) => void;
}

/** What the Session is, and how to everything that it runs on. */
export function Overview({
  api,
  t,
  snapshot,
  busy,
  compact,
  open,
  visit,
}: Shared & {
  snapshot: Snapshot;
  busy: boolean;
  compact: (instructions: string) => Promise<void>;
  open: (page: Page) => void;
  visit: (session: string) => void;
}) {
  const { Session: session, ConfigSnapshot: config } = snapshot;
  const [instructions, setInstructions] = useState('');
  const compacts = supports(api, 'ContextCompaction') && !!config.Recipe.Compaction && session.State === 'Active';
  const lineage = config.Lineage;
  const remembers = !!snapshot.SourceMemoryContext;
  const prompts = frozenPrompts(config).length;
  return (
    <div className="inspector-overview">
      <ContextCard
        snapshot={snapshot}
        t={t}
        end={
          compacts && (
            <Menu
              icon="squeeze"
              label={t('compact')}
              panel
              content={
                <CompactForm
                  t={t}
                  disabled={busy}
                  value={instructions}
                  edit={setInstructions}
                  submit={() => void compact(instructions)}
                />
              }
            />
          )
        }
      />
      <Group>
        <Fact icon="agent" label={t('recipe')}>
          {config.Recipe.Id}
          {session.State !== 'Active' && <StateTag state={session.State} t={t} />}
        </Fact>
        <Fact icon="spark" label={t('capabilityModel')}>
          <span title={`${frozenVersion(config.Binding)} · ${instanceText(config.Instance.Id, [config.Instance])}`}>
            {config.Binding.Id}
          </span>
        </Fact>
        <Fact icon="folder" label={t('inspectPlace')}>
          {place(session)}
        </Fact>
        {session.Worktree && (
          <Fact icon="branch" label={t('columnWorktree')}>
            <span title={session.Worktree.Branch}>{session.Worktree.Name}</span>
          </Fact>
        )}
        {lineage && (
          <Fact icon="back" label={t('historyParent')}>
            <button type="button" className="info-id" onClick={() => visit(lineage.ParentSessionId)}>
              {lineage.ParentSessionId.slice(0, 8)}
            </button>
          </Fact>
        )}
        <Fact icon="clock" label={t('columnCreated')}>
          {formatDate(session.CreatedAt)}
        </Fact>
        <Fact icon="key" label={t('sessionId')}>
          <Identifier value={session.Id} t={t} />
        </Fact>
      </Group>
      <Group>
        {snapshot.Runs.length > 0 && (
          <OpenRow
            icon="run"
            title={t('inspectRuns')}
            end={<Count value={snapshot.Runs.length} />}
            open={() => open({ kind: 'runs' })}
          />
        )}
        {(snapshot.Compaction || snapshot.AutomaticCompaction) && (
          <OpenRow icon="squeeze" title={t('inspectCompaction')} open={() => open({ kind: 'compaction' })} />
        )}
        {prompts > 0 && (
          <OpenRow
            icon="text"
            title={t('inspectPrompts')}
            end={<Count value={prompts} />}
            open={() => open({ kind: 'prompts' })}
          />
        )}
        <OpenRow icon="parts" title={t('inspectParts')} open={() => open({ kind: 'parts' })} />
        <OpenRow icon="spark" title={t('composition')} open={() => open({ kind: 'capabilities' })} />
        {remembers && <OpenRow icon="memory" title={t('inspectMemory')} open={() => open({ kind: 'memory' })} />}
      </Group>
    </div>
  );
}
function Count({ value }: { value: number }) {
  return <span className="info-count">{value}</span>;
}

/** The Runs of the Session, the latest first. */
export function Runs({ runs, t, open }: { runs: RunView[]; t: Translate; open: (page: Page) => void }) {
  return (
    <Group>
      {runs
        .map((run, index) => (
          <OpenRow
            key={run.Id}
            title={t('inspectRun', { Number: String(index + 1) })}
            end={
              <>
                <Distance instant={run.CreatedAt} />
                <StateDot state={run.State} t={t} />
              </>
            }
            open={() => open({ kind: 'run', run })}
          />
        ))
        .reverse()}
    </Group>
  );
}

/** The configuration a Run was started with; null when it cannot be read. */
function useRunConfig({ api, report }: Pick<Shared, 'api' | 'report'>, run: string | undefined) {
  const [read, setRead] = useState<{ run: string; config: SessionSnapshot | null }>();
  useEffect(() => {
    if (!run) return;
    let current = true;
    void readRunSnapshot(api, run).then(
      (config) => current && setRead({ run, config }),
      (error) => {
        if (!current) return;
        setRead({ run, config: null });
        report(error);
      },
    );
    return () => {
      current = false;
    };
  }, [api, report, run]);
  return read?.run === run ? read?.config : undefined;
}

export function RunPage({ api, t, report, run, open }: Shared & { run: RunView; open: (page: Page) => void }) {
  const config = useRunConfig({ api, report }, run.Id);
  return (
    <>
      {run.Error && (
        <p className="info-error" role="alert">
          <code>{run.Error.Code}</code> {run.Error.Message}
        </p>
      )}
      <Group>
        <Fact label={t('columnState')}>
          <StateTag state={run.State} t={t} />
        </Fact>
        <Fact label={t('columnCreated')}>{formatDate(run.CreatedAt)}</Fact>
        {config && (
          <>
            <Fact label={t('recipe')}>{frozenVersion(config.Recipe)}</Fact>
            <Fact label={t('capabilityModel')}>{frozenVersion(config.Binding)}</Fact>
          </>
        )}
        <Fact label={t('runId')}>
          <Identifier value={run.Id} t={t} />
        </Fact>
      </Group>
      {config === null ? (
        <p role="status">{t('snapshotUnavailable')}</p>
      ) : (
        <Group>
          <OpenRow icon="text" title={t('inspectPrompts')} open={() => open({ kind: 'prompts', run })} />
          <OpenRow icon="parts" title={t('inspectParts')} open={() => open({ kind: 'parts', run })} />
        </Group>
      )}
    </>
  );
}

/** The prompts or the parts of the Agent, as the Session or one of its Runs keeps them. */
export function FrozenPage({
  api,
  t,
  report,
  kind,
  snapshot,
  run,
}: Shared & { kind: 'prompts' | 'parts'; snapshot: Snapshot; run?: RunView }) {
  const read = useRunConfig({ api, report }, run?.Id);
  const config = run ? read : snapshot.ConfigSnapshot;
  if (!config) return <p role="status">{t(config === null ? 'snapshotUnavailable' : 'loading')}</p>;
  if (kind === 'prompts')
    return (
      <div className="frozen-prompts">
        {frozenPrompts(config).map(([purpose, prompt]) => (
          <FrozenPrompt
            key={`${purpose}/${promptSource(prompt)}/${prompt.Sha256}`}
            api={api}
            purpose={purpose}
            prompt={prompt}
            t={t}
            report={report}
          />
        ))}
      </div>
    );
  const route = config.GatewayRoutes?.[frozenVersion(config.Binding)]?.Route;
  return (
    <>
      <Group>
        <Fact label={t('recipe')}>{frozenVersion(config.Recipe)}</Fact>
        <Fact label={t('binding')}>{frozenVersion(config.Binding)}</Fact>
        <Fact label={t('instance')}>{instanceText(config.Instance.Id, [config.Instance])}</Fact>
        {route && <Fact label={t('gatewayModelRoute')}>{frozenVersion(route)}</Fact>}
      </Group>
      <Controls value={config.Recipe.PinnedControls} label={t('snapshotPinnedControls')} />
      {run && <Controls value={run.Controls} label={t('snapshotRunControls')} />}
      <Controls value={snapshot.Session.Controls} label={t('snapshotSessionControls')} />
      {config.Settings && <FrozenLayers settings={config.Settings} t={t} />}
      <CompositionGraph snapshot={config} t={t} />
    </>
  );
}
