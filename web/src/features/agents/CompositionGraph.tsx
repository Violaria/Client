import { driverName, instanceText } from '../configuration/instanceName.ts';
import { useMemo, useState } from 'react';
import type { SessionSnapshot } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import { displayPrompt } from '../conversation/promptDiff.ts';
import { frozenComposition, frozenVersion, promptSource } from './frozenComposition.ts';
import type { FrozenAgent } from './frozenComposition.ts';

type Props = { t: Translate };

function ModelNode({ agent, t }: { agent: FrozenAgent } & Props) {
  const { Binding: binding, Instance: instance } = agent.model;
  return (
    <details>
      <summary>
        {t('binding')} · <code>{frozenVersion(binding)}</code>
      </summary>
      <dl>
        <dt>{t('capabilityModel')}</dt>
        <dd>
          <code>{binding.ProviderModel}</code>
        </dd>
        <dt>{t('instance')}</dt>
        <dd>
          <span title={frozenVersion(instance)}>{instanceText(instance.Id, [instance])}</span>
        </dd>
        {agent.route && (
          <>
            <dt>{t('gatewayModelRoute')}</dt>
            <dd>
              <code>{frozenVersion(agent.route.Route)}</code>
            </dd>
            <dt>{t('agentGraphRoutePolicy')}</dt>
            <dd>
              <code>{frozenVersion(agent.route.Policy)}</code>
            </dd>
            <dt>{t('gatewayCandidates')}</dt>
            <dd>
              <ul>
                {agent.route.Route.Candidates.map((candidate) => (
                  <li key={candidate.Id}>
                    <code>
                      {candidate.Id} · {candidate.Target.Reference.Id}
                    </code>
                  </li>
                ))}
              </ul>
            </dd>
          </>
        )}
      </dl>
    </details>
  );
}

function BindingNodes({ agent, t }: { agent: FrozenAgent } & Props) {
  return (
    <div className="agent-graph-bindings">
      <ModelNode agent={agent} t={t} />
      {agent.prompts.map(({ purpose, binding, saved }) => (
        <details key={purpose}>
          <summary>
            {t('prompt')} · <code>{purpose}</code>
          </summary>
          {binding.Mode === 'None' ? (
            <p>{t('snapshotNoPrompt')}</p>
          ) : (
            <p>
              <code>
                {saved
                  ? promptSource(saved)
                  : (binding.Reference?.Id ??
                    (binding.Parts ?? []).map((part) => part.Prompt?.Id ?? part.Document?.Path).join(' + '))}
              </code>
            </p>
          )}
          {saved && (
            <p>
              SHA-256 · <code>{saved.Sha256}</code>
            </p>
          )}
        </details>
      ))}
      {agent.tools.map(({ name, definition, approval }) => (
        <details key={`tool/${name}`}>
          <summary>
            {t('agentGraphTool')} · <code>{name}</code>
          </summary>
          {definition ? (
            <>
              <p>{displayPrompt(definition.Description)}</p>
              <p>
                {t('agentGraphToolDigest')} · <code>{definition.ImplementationDigest}</code>
              </p>
            </>
          ) : (
            <p>{t('agentGraphMissing')}</p>
          )}
          {approval && <p>{t('agentGraphApproval')}</p>}
        </details>
      ))}
      {agent.nativeTools.map(({ Driver: driver, Tool: tool }) => (
        <details key={`native/${driver}/${tool}`}>
          <summary>
            {t('agentGraphNativeTool')} · <code>{tool}</code>
          </summary>
          <p>
            {t('capabilityDriver')} · <code>{driverName(driver)}</code>
          </p>
        </details>
      ))}
      {Object.entries(agent.skills).map(([alias, reference]) => (
        <details key={`skill/${alias}`}>
          <summary>
            {t('skill')} · <code>{alias}</code>
          </summary>
          <p>
            <code>{frozenVersion(reference)}</code>
          </p>
        </details>
      ))}
    </div>
  );
}

export function CompositionGraph({ snapshot, t }: { snapshot: SessionSnapshot } & Props) {
  const { primary, children } = useMemo(() => frozenComposition(snapshot), [snapshot]);
  const [alias, choose] = useState<string | null>(null);
  const selected = alias !== null && children.has(alias) ? alias : null;
  const agent = selected === null ? primary : children.get(selected)?.agent;
  return (
    <section className="agent-graph" aria-label={t('agentGraphTitle')}>
      <div className="agent-graph-primary">
        <button type="button" aria-pressed={selected === null} onClick={() => choose(null)}>
          <strong>Deferent</strong> <code>{frozenVersion(primary.reference)}</code>
        </button>
      </div>
      {children.size > 0 && (
        <div className="agent-graph-roles">
          <h4>{t('agentGraphRoles')}</h4>
          <ul>
            {[...children].map(([name, { reference }]) => (
              <li key={name}>
                <button type="button" aria-pressed={selected === name} onClick={() => choose(name)}>
                  <strong>{name}</strong> <code>{frozenVersion(reference)}</code>
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}
      <section className="agent-graph-selection" aria-label={t('agentGraphBindings')}>
        <h4>{t('agentGraphBindings')}</h4>
        {agent ? (
          <>
            {selected !== null && agent.delegates.length > 0 && (
              <div className="agent-graph-delegates">
                <h5>{t('agentGraphDelegates')}</h5>
                <ul>
                  {agent.delegates.map((name) => (
                    <li key={name}>
                      <button type="button" onClick={() => choose(name)}>
                        <code>{name}</code>
                      </button>
                    </li>
                  ))}
                </ul>
              </div>
            )}
            <BindingNodes key={selected === null ? 'primary' : `role/${selected}`} agent={agent} t={t} />
          </>
        ) : (
          <p>{t('agentGraphMissing')}</p>
        )}
      </section>
    </section>
  );
}
