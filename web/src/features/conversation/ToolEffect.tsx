import type { EffectReceipt, ToolPreview } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import type { Api } from '../../api.ts';
import { ResearchEvidence } from '../research/Evidence.tsx';
import { FileChange, FileReceipt } from './FileChange.tsx';
import { quoted } from '../permissions/client.ts';

/** The command as one would type it; a script given to a shell stands alone. */
function commandLine(program: string, words: readonly string[]) {
  if ((words[0] === '-c' || words[0] === '-lc') && words[1]) return words[1];
  return [program, ...words.map(quoted)].join(' ');
}

export function ToolPreviewView({ preview, t }: { preview: ToolPreview; t: Translate }) {
  if (preview.kind === 'jobInteraction')
    return (
      <section className="job-preview">
        <h4>{t('interactJob')}</h4>
        <p>
          {t('jobId')}: <code>{preview.jobInteraction.jobId}</code>
        </p>
        <p>
          {t('previewDigest')}: <code>{preview.digest}</code>
        </p>
        <pre>{JSON.stringify(preview.jobInteraction, null, 2)}</pre>
      </section>
    );
  if (preview.kind === 'research') {
    const p = preview.research;
    return (
      <section className="research-preview">
        <h4>{t('researchPreview')}</h4>
        <p>{p.action.kind === 'search' ? p.action.request.query : p.action.request.url}</p>
        <p>
          {t('researchEgress')}: <code>{p.scope.egressRef}</code>
        </p>
        <p>
          {t('researchRequestLimit')}: {p.budget.maxRequests}
        </p>
        <p>
          {t('previewDigest')}: <code>{preview.digest}</code>
        </p>
        <details>
          <summary>{t('details')}</summary>
          <pre>{JSON.stringify(p, null, 2)}</pre>
        </details>
      </section>
    );
  }
  if (preview.kind === 'mcp')
    return (
      <section className="mcp-preview">
        <h4>{t('mcpPreview')}</h4>
        <p>
          {preview.mcp.serverId} · {preview.mcp.remoteName} · {preview.mcp.protocolVersion}
        </p>
        <p>
          {t('workspace')}: {preview.mcp.workspaceId}
        </p>
        <p>
          {t('mcpArgumentsDigest')}: <code>{preview.mcp.argumentsDigest}</code>
        </p>
        <p>
          {t('previewDigest')}: <code>{preview.digest}</code>
        </p>
        <details>
          <summary>{t('details')}</summary>
          <pre>{JSON.stringify(preview.mcp, null, 2)}</pre>
        </details>
      </section>
    );
  if (preview.kind === 'fileChange') return <FileChange preview={preview} t={t} />;
  if (preview.kind === 'job')
    return (
      <section className="job-preview">
        <h4>{t('jobPreview')}</h4>
        <p>
          {t('jobKind')}: <code>{preview.job.kind}</code>
        </p>
        <p>
          {t('previewDigest')}: <code>{preview.digest}</code>
        </p>
        <p>
          {t('commandExecutorHash')}: <code>{preview.job.executorDigest}</code>
        </p>
        <pre>{JSON.stringify(preview.job, null, 2)}</pre>
      </section>
    );
  const c = preview.command;
  // A command a computer runs as its operator.
  const hosted = c.isolation === 'none';
  const fields: [string, string][] = hosted
    ? [
        [t('commandProgram'), c.program],
        [t('commandDirectory'), c.cwd],
        [t('commandTimeout'), String(c.timeoutSeconds)],
        [t('commandOutputLimit'), String(c.outputLimitBytes)],
        [t('previewDigest'), preview.digest],
      ]
    : [
        [t('commandProgram'), `${c.programId} · ${c.program}`],
        [t('commandArguments'), JSON.stringify(c.arguments, null, 2)],
        [t('commandWorkspace'), `${c.workspaceId} · ${c.cwd}`],
        [t('commandIsolation'), c.isolation],
        [t('commandNetwork'), t('commandNetworkDisabled')],
        [t('commandEnvironment'), JSON.stringify(c.environment, null, 2)],
        [t('commandTimeout'), String(c.timeoutSeconds)],
        [t('commandOutputLimit'), String(c.outputLimitBytes)],
        [t('commandProgramHash'), c.programSha256],
        [t('commandDirectoryHash'), c.directoryFingerprint],
        [t('commandExecutorHash'), c.executorDigest],
        [t('previewDigest'), preview.digest],
      ];
  return (
    <section className="command-preview" aria-label={t('commandPreview')}>
      <pre className="command-line">{commandLine(c.programId, c.arguments)}</pre>
      <p className="muted">{hosted ? c.cwd : `${c.workspaceId} · ${c.cwd}`}</p>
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
  if (receipt.kind === 'jobInteraction')
    return (
      <section className="job-receipt">
        <ToolPreviewView preview={receipt.jobInteraction.preview} t={t} />
        <pre>{JSON.stringify(receipt.jobInteraction.value, null, 2)}</pre>
      </section>
    );
  if (receipt.kind === 'research') {
    const r = receipt.research;
    return (
      <section className="research-receipt">
        <h4>{t('researchReceipt')}</h4>
        {content !== undefined && <pre>{JSON.stringify(content, null, 2)}</pre>}
        <p>
          {t('researchEvidence')}: <code>{r.evidence.id}</code>
        </p>
        <p>
          SHA-256: <code>{r.evidence.sha256}</code>
        </p>
        <p>
          {t('researchWireBytes')}: {r.wireBytes} · {t('researchDecodedBytes')}: {r.decodedBytes}
        </p>
        <details>
          <summary>{t('researchPreview')}</summary>
          <ToolPreviewView preview={r.preview} t={t} />
        </details>
        {api && session && report && (
          <ResearchEvidence
            key={`${session}:${r.evidence.id}`}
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
  if (receipt.kind === 'mcp')
    return (
      <section className="mcp-receipt">
        <h4>{t('mcpReceipt')}</h4>
        <p>
          {t('mcpResultDigest')}: <code>{receipt.mcp.resultDigest}</code>
        </p>
        <ToolPreviewView preview={receipt.mcp.preview} t={t} />
      </section>
    );
  if (receipt.kind === 'fileChange') return <FileReceipt receipt={receipt} t={t} />;
  if (receipt.kind === 'jobSubmission')
    return (
      <section className="job-receipt">
        <p>{t('jobAccepted')}</p>
        <p>
          {t('jobId')}: <code>{receipt.jobSubmission.jobId}</code>
        </p>
      </section>
    );
  const c = receipt.command;
  return (
    <section className="command-receipt" aria-label={t('commandReceipt')}>
      <h4>{t('commandReceipt')}</h4>
      <p>
        {t('commandExit')}: <code>{c.exitCode ?? '∅'}</code> · {t('commandSignal')}: <code>{c.signal ?? '∅'}</code> ·{' '}
        {t('commandDuration')}: <code>{c.durationMs}</code>
      </p>
      <p>
        {t('commandStdout')}
        {c.stdoutTruncated ? ` · ${t('commandTruncated')}` : ''}
      </p>
      <pre aria-label={t('commandStdout')}>{c.stdout}</pre>
      <p>
        {t('commandStderr')}
        {c.stderrTruncated ? ` · ${t('commandTruncated')}` : ''}
      </p>
      <pre aria-label={t('commandStderr')}>{c.stderr}</pre>
      <details>
        <summary>{t('commandPreview')}</summary>
        <ToolPreviewView preview={c.preview} t={t} />
      </details>
    </section>
  );
}
