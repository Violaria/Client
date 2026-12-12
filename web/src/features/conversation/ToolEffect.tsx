import type { EffectReceipt, ToolPreview } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import type { Api } from '../../api.ts';
import { ResearchEvidence } from '../research/Evidence.tsx';
import { FileChange, FileReceipt } from './FileChange.tsx';
import { quoted } from '../permissions/client.ts';
import { Icon } from '../../app/Menu.tsx';

/** What an approved remote command holds: the device that runs it, its folder and the command. */
type RemotePlan = { Device: { Id: string; Number: number; Name: string }; Folder?: string; Preview: ToolPreview };
function remotePlan(value: unknown): RemotePlan | undefined {
  const plan = value as Partial<RemotePlan> | undefined;
  return plan?.Device && plan.Preview?.Kind === 'Command' ? (plan as RemotePlan) : undefined;
}

/** The command as one would type it; a script given to a shell stands alone. */
function commandLine(program: string, words: readonly string[]) {
  if ((words[0] === '-c' || words[0] === '-lc') && words[1]) return words[1];
  return [program, ...words.map(quoted)].join(' ');
}

export function ToolPreviewView({ preview, t }: { preview: ToolPreview; t: Translate }) {
  if (preview.Kind === 'JobInteraction')
    return (
      <section className="job-preview">
        <h4>{t('interactJob')}</h4>
        <p>
          {t('jobId')}: <code>{preview.JobInteraction.JobId}</code>
        </p>
        <p>
          {t('previewDigest')}: <code>{preview.Digest}</code>
        </p>
        <pre>{JSON.stringify(preview.JobInteraction, null, 2)}</pre>
      </section>
    );
  if (preview.Kind === 'Research') {
    const p = preview.Research;
    return (
      <section className="research-preview">
        <h4>{t('researchPreview')}</h4>
        <p>{p.Action.Kind === 'Search' ? p.Action.Request.Query : p.Action.Request.Url}</p>
        <p>
          {t('researchEgress')}: <code>{p.Scope.EgressRef}</code>
        </p>
        <p>
          {t('researchRequestLimit')}: {p.Budget.MaxRequests}
        </p>
        <p>
          {t('previewDigest')}: <code>{preview.Digest}</code>
        </p>
        <details>
          <summary>{t('details')}</summary>
          <pre>{JSON.stringify(p, null, 2)}</pre>
        </details>
      </section>
    );
  }
  if (preview.Kind === 'Mcp')
    return (
      <section className="mcp-preview">
        <h4>{t('mcpPreview')}</h4>
        <p>
          {preview.Mcp.ServerId} · {preview.Mcp.RemoteName} · {preview.Mcp.ProtocolVersion}
        </p>
        <p>
          {t('workspace')}: {preview.Mcp.WorkspaceId}
        </p>
        <p>
          {t('mcpArgumentsDigest')}: <code>{preview.Mcp.ArgumentsDigest}</code>
        </p>
        <p>
          {t('previewDigest')}: <code>{preview.Digest}</code>
        </p>
        <details>
          <summary>{t('details')}</summary>
          <pre>{JSON.stringify(preview.Mcp, null, 2)}</pre>
        </details>
      </section>
    );
  if (preview.Kind === 'FileChange') return <FileChange preview={preview} t={t} />;
  if (preview.Kind === 'Job' && preview.Job.Kind === 'RemoteCommand') {
    const remote = remotePlan(preview.Job.Prepared);
    if (remote)
      return (
        <section className="job-preview remote-command">
          <p className="remote-device">
            <Icon name="device" />
            <strong>#{remote.Device.Number}</strong>
            <span>{remote.Device.Name}</span>
            {remote.Folder && <code>{remote.Folder}</code>}
          </p>
          <ToolPreviewView preview={remote.Preview} t={t} />
        </section>
      );
  }
  if (preview.Kind === 'Job')
    return (
      <section className="job-preview">
        <h4>{t('jobPreview')}</h4>
        <p>
          {t('jobKind')}: <code>{preview.Job.Kind}</code>
        </p>
        <p>
          {t('previewDigest')}: <code>{preview.Digest}</code>
        </p>
        <p>
          {t('commandExecutorHash')}: <code>{preview.Job.ExecutorDigest}</code>
        </p>
        <pre>{JSON.stringify(preview.Job, null, 2)}</pre>
      </section>
    );
  const c = preview.Command;
  // A command a device runs as its operator.
  const hosted = c.Isolation === 'None';
  const fields: [string, string][] = hosted
    ? [
        [t('commandProgram'), c.Program],
        [t('commandDirectory'), c.Cwd],
        [t('commandTimeout'), String(c.TimeoutSeconds)],
        [t('commandOutputLimit'), String(c.OutputLimitBytes)],
        [t('previewDigest'), preview.Digest],
      ]
    : [
        [t('commandProgram'), `${c.ProgramId} · ${c.Program}`],
        [t('commandArguments'), JSON.stringify(c.Arguments, null, 2)],
        [t('commandWorkspace'), `${c.WorkspaceId} · ${c.Cwd}`],
        [t('commandIsolation'), c.Isolation],
        [t('commandNetwork'), t('commandNetworkDisabled')],
        [t('commandEnvironment'), JSON.stringify(c.Environment, null, 2)],
        [t('commandTimeout'), String(c.TimeoutSeconds)],
        [t('commandOutputLimit'), String(c.OutputLimitBytes)],
        [t('commandProgramHash'), c.ProgramSha256],
        [t('commandDirectoryHash'), c.DirectoryFingerprint],
        [t('commandExecutorHash'), c.ExecutorDigest],
        [t('previewDigest'), preview.Digest],
      ];
  return (
    <section className="command-preview" aria-label={t('commandPreview')}>
      <pre className="command-line">{commandLine(c.ProgramId, c.Arguments)}</pre>
      <p className="muted">{hosted ? c.Cwd : `${c.WorkspaceId} · ${c.Cwd}`}</p>
      <details className="disclosure">
        <summary>{t('commandPreview')}</summary>
        <dl>
          {fields.map(([label, value]) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd>
                <pre>{value}</pre>
              </dd>
            </div>
          ))}
        </dl>
      </details>
    </section>
  );
}

export function ToolReceiptView({
  receipt,
  t,
  content,
  api,
  session,
  report,
}: {
  receipt: EffectReceipt;
  t: Translate;
  content?: unknown;
  api?: Api;
  session?: string;
  report?: (e: unknown) => void;
}) {
  if (receipt.Kind === 'JobInteraction')
    return (
      <section className="job-receipt">
        <ToolPreviewView preview={receipt.JobInteraction.Preview} t={t} />
        <pre>{JSON.stringify(receipt.JobInteraction.Value, null, 2)}</pre>
      </section>
    );
  if (receipt.Kind === 'Research') {
    const r = receipt.Research;
    return (
      <section className="research-receipt">
        <h4>{t('researchReceipt')}</h4>
        {content !== undefined && <pre>{JSON.stringify(content, null, 2)}</pre>}
        <p>
          {t('researchEvidence')}: <code>{r.Evidence.Id}</code>
        </p>
        <p>
          SHA-256: <code>{r.Evidence.Sha256}</code>
        </p>
        <p>
          {t('researchWireBytes')}: {r.WireBytes} · {t('researchDecodedBytes')}: {r.DecodedBytes}
        </p>
        <details>
          <summary>{t('researchPreview')}</summary>
          <ToolPreviewView preview={r.Preview} t={t} />
        </details>
        {api && session && report && (
          <ResearchEvidence
            key={`${session}:${r.Evidence.Id}`}
            api={api}
            session={session}
            receipt={r}
            t={t}
            report={report}
          />
        )}
      </section>
    );
  }
  if (receipt.Kind === 'Mcp')
    return (
      <section className="mcp-receipt">
        <h4>{t('mcpReceipt')}</h4>
        <p>
          {t('mcpResultDigest')}: <code>{receipt.Mcp.ResultDigest}</code>
        </p>
        <ToolPreviewView preview={receipt.Mcp.Preview} t={t} />
      </section>
    );
  if (receipt.Kind === 'FileChange') return <FileReceipt receipt={receipt} t={t} />;
  if (receipt.Kind === 'JobSubmission')
    return (
      <section className="job-receipt">
        <p>{t('jobAccepted')}</p>
        <p>
          {t('jobId')}: <code>{receipt.JobSubmission.JobId}</code>
        </p>
      </section>
    );
  const c = receipt.Command;
  return (
    <section className="command-receipt" aria-label={t('commandReceipt')}>
      <h4>{t('commandReceipt')}</h4>
      <p>
        {t('commandExit')}: <code>{c.ExitCode ?? '∅'}</code> · {t('commandSignal')}: <code>{c.Signal ?? '∅'}</code> ·{' '}
        {t('commandDuration')}: <code>{c.DurationMs}</code>
      </p>
      <p>
        {t('commandStdout')}
        {c.StdoutTruncated ? ` · ${t('commandTruncated')}` : ''}
      </p>
      <pre aria-label={t('commandStdout')}>{c.Stdout}</pre>
      <p>
        {t('commandStderr')}
        {c.StderrTruncated ? ` · ${t('commandTruncated')}` : ''}
      </p>
      <pre aria-label={t('commandStderr')}>{c.Stderr}</pre>
      <details>
        <summary>{t('commandPreview')}</summary>
        <ToolPreviewView preview={c.Preview} t={t} />
      </details>
    </section>
  );
}
