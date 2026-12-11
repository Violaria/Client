import { instanceText } from '../configuration/instanceName.ts';
import { useEffect, useState } from 'react';
import type { SessionSnapshot, SessionView, RunView } from '@armillary/protocol';
import { CompositionGraph } from '../agents/CompositionGraph.tsx';
import { frozenVersion } from '../agents/frozenComposition.ts';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { FrozenPrompt } from './PromptSnapshot.tsx';
import { readRunSnapshot } from './snapshotClient.ts';
import { Select } from '../../app/Select.tsx';

interface Props {
  api: Api;
  config: SessionSnapshot;
  session: SessionView;
  runs: RunView[];
  t: Translate;
  report: (error: unknown) => void;
}

function StoredControls({ value, label }: { value?: SessionView['Controls']; label: string }) {
  if (!value || Object.keys(value).length === 0) return null;
  return (
    <section>
      <h4>{label}</h4>
      <dl>
        {Object.entries(value).map(([name, field]) => (
          <div key={name}>
            <dt>
              <code>{name}</code>
            </dt>
            <dd>
              <code>{JSON.stringify(field)}</code>
            </dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

export function ConfigurationSnapshot({ api, config, session, runs, t, report }: Props) {
  const [runId, setRunId] = useState('');
  const [read, setRead] = useState<{ runId: string; config?: SessionSnapshot }>();
  const run = runs.find((item) => item.Id === runId);
  const selected = run?.Id;
  const runConfig = read?.runId === selected ? read?.config : undefined;
  const value = run ? runConfig : config;
  const route = value?.GatewayRoutes?.[frozenVersion(value.Binding)]?.Route;

  useEffect(() => {
    if (!selected) return;
    let current = true;
    void readRunSnapshot(api, selected).then(
      (result) => {
        if (current) setRead({ runId: selected, config: result });
      },
      (error) => {
        if (current) {
          setRead({ runId: selected });
          report(error);
        }
      },
    );
    return () => {
      current = false;
    };
  }, [api, report, selected]);

  return (
    <section className="configuration-snapshot">
      <h3>{t('frozenConfiguration')}</h3>
      <label>
        {t('snapshotScope')}
        <Select
          value={selected ?? ''}
          onChange={(event) => {
            setRead(undefined);
            setRunId(event.target.value);
          }}
        >
          <option value="">{t('snapshotSession')}</option>
          {runs.map((item) => (
            <option key={item.Id} value={item.Id}>
              {t('snapshotRun', { Id: item.Id })}
            </option>
          ))}
        </Select>
      </label>
      {!value ? (
        <p role="status">{t(read?.runId === selected ? 'snapshotUnavailable' : 'loading')}</p>
      ) : (
        <>
          <CompositionGraph key={selected ? `run/${selected}` : `session/${session.Id}`} snapshot={value} t={t} />
          <dl className="snapshot-versions">
            <div>
              <dt>{t('recipe')}</dt>
              <dd>
                <code>{frozenVersion(value.Recipe)}</code>
              </dd>
            </div>
            <div>
              <dt>{t('binding')}</dt>
              <dd>
                <code>{frozenVersion(value.Binding)}</code>
              </dd>
            </div>
            <div>
              <dt>{t('instance')}</dt>
              <dd>
                <span title={frozenVersion(value.Instance)}>{instanceText(value.Instance.Id, [value.Instance])}</span>
              </dd>
            </div>
            {route && (
              <div>
                <dt>{t('gatewayModelRoute')}</dt>
                <dd>
                  <code>{frozenVersion(route)}</code>
                </dd>
              </div>
            )}
          </dl>
          <p>{t('snapshotControlsScope')}</p>
          <div className="snapshot-controls">
            <StoredControls value={value.Recipe.PinnedControls} label={t('snapshotPinnedControls')} />
            {run && <StoredControls value={run.Controls} label={t('snapshotRunControls')} />}
            <StoredControls value={session.Controls} label={t('snapshotSessionControls')} />
          </div>
          {Object.entries(value.Recipe.Prompts)
            .filter(([, binding]) => binding.Mode === 'None')
            .map(([purpose]) => (
              <p key={purpose}>
                <code>{purpose}</code> · {t('snapshotNoPrompt')}
              </p>
            ))}
          {Object.entries(value.Prompts).map(([purpose, prompt]) => (
            <FrozenPrompt
              key={`${purpose}/${frozenVersion(prompt.Reference)}/${prompt.Sha256}`}
              api={api}
              purpose={purpose}
              prompt={prompt}
              t={t}
              report={report}
            />
          ))}
          {Object.entries(value.ModelSelectors ?? {}).map(([key, selector]) => (
            <FrozenPrompt
              key={key}
              purpose={`${key}/candidateSelection`}
              prompt={selector.Prompt}
              api={api}
              t={t}
              report={report}
            />
          ))}
          {Object.entries(value.AgentDefinitions ?? {})
            .flatMap(([alias, agent]) => [
              ...(agent.Prompt ? [[alias, agent.Prompt] as const] : []),
              ...(agent.SourceMemoryPrompt ? [[`${alias}/sourceMemory`, agent.SourceMemoryPrompt] as const] : []),
            ])
            .map(([purpose, prompt]) => (
              <FrozenPrompt
                key={`agent/${purpose}/${frozenVersion(prompt.Reference)}/${prompt.Sha256}`}
                api={api}
                purpose={purpose}
                prompt={prompt}
                t={t}
                report={report}
              />
            ))}
        </>
      )}
    </section>
  );
}
