import { phoneActions } from '../devices/phones.ts';
import type { EffectReceipt, ToolPreview, TransferManifest } from '@armillary/protocol';
import type { Translate } from '../../l10n.ts';
import type { Api } from '../../api.ts';
import { ResearchEvidence } from '../research/Evidence.tsx';
import { FileChange, FileReceipt, PatchChange } from './FileChange.tsx';
import { quoted } from '../permissions/client.ts';
import { size } from '../devices/names.ts';
import { MailPreviewView } from './MailView.tsx';
import { DeviceMark } from '../devices/DeviceMark.tsx';

/** What an approved remote command holds: the device that runs it, its folder and the command. */
type RemotePlan = { Device: { Id: string; Number: number; Name: string }; Folder?: string; Preview: ToolPreview };
function remotePlan(value: unknown): RemotePlan | undefined {
  const plan = value as Partial<RemotePlan> | undefined;
  return plan?.Device && plan.Preview?.Kind === 'Command' ? (plan as RemotePlan) : undefined;
}

/** What an approved transfer holds: its two ends, what it copies and the file it may replace. */
type TransferEnd = { Device: { Id: string; Number: number; Name: string }; Path: string };
type TransferPlan = { From: TransferEnd; To: TransferEnd; Manifest: TransferManifest; Replace?: { Sha256: string } };
function transferPlan(value: unknown): TransferPlan | undefined {
  const plan = value as Partial<TransferPlan> | undefined;
  return plan?.From?.Device && plan.To?.Device && plan.Manifest ? (plan as TransferPlan) : undefined;
}
/** The files of a transfer shown before the rest are counted. */
const shownFiles = 20;

function TransferPreview({ plan, t }: { plan: TransferPlan; t: Translate }) {
  const end = (label: string, side: TransferEnd) => (
    <>
      <span className="transfer-role">{label}</span>
      <DeviceMark id={side.Device.Id} />
      <strong>#{side.Device.Number}</strong>
      <span>{side.Device.Name}</span>
      <code>{side.Path}</code>
    </>
  );
  const files = plan.Manifest.Files;
  return (
    <section className="job-preview remote-transfer">
      <div className="transfer-ends">
        {end(t('transferFrom'), plan.From)}
        {end(t('transferTo'), plan.To)}
      </div>
      <p>{t('transferFiles', { Count: files.length, Size: size(plan.Manifest.Bytes) })}</p>
      {plan.Replace && <p className="transfer-replace">{t('transferReplace', { Sha256: plan.Replace.Sha256 })}</p>}
      <ul className="transfer-files">
        {files.slice(0, shownFiles).map((file) => (
          <li key={file.Path}>
            <span>{file.Path}</span>
            <span>{size(file.Bytes)}</span>
            <code title={file.Sha256}>{file.Sha256.slice(0, 16)}</code>
          </li>
        ))}
        {files.length > shownFiles && <li>… {files.length - shownFiles}</li>}
      </ul>
    </section>
  );
}

/** The command as one would type it; a script given to a shell stands alone. */
function commandLine(program: string, words: readonly string[]) {
  if ((words[0] === '-c' || words[0] === '-lc') && words[1]) return words[1];
  return [program, ...words.map(quoted)].join(' ');
}

export function ToolPreviewView({ preview, t }: { preview: ToolPreview; t: Translate }) {
  if (preview.Kind === 'Phone')
    return (
      <section className="job-preview phone-preview">
        <p>
          {t('devicePhonePreview', {
            Action: t(phoneActions[preview.Phone.Action]),
            Package: preview.Phone.Package,
            Phone: preview.Phone.PhoneId,
          })}
        </p>
        {preview.Phone.ReviewId && (
          <p>
            {t('reviewId')} <code>{preview.Phone.ReviewId}</code>
            {['OpenChat', 'SendMessage'].includes(preview.Phone.Action) && <> · {t('reviewBefore')}</>}
          </p>
        )}
        <p>
          {t('previewDigest')}: <code>{preview.Digest}</code>
        </p>
      </section>
    );
  if (preview.Kind === 'Mail') return <MailPreviewView mail={preview.Mail} t={t} />;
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
  if (preview.Kind === 'Patch') return <PatchChange preview={preview} t={t} />;
  if (preview.Kind === 'Job' && preview.Job.Kind === 'Transfer') {
    const plan = transferPlan(preview.Job.Prepared);
    if (plan) return <TransferPreview plan={plan} t={t} />;
  }
  if (preview.Kind === 'Job' && preview.Job.Kind === 'RemoteCommand') {
    const remote = remotePlan(preview.Job.Prepared);
    if (remote)
      return (
        <section className="job-preview remote-command">
          <p className="remote-device">
            <DeviceMark id={remote.Device.Id} />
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
  if (receipt.Kind === 'Phone') {
    const plan = receipt.Phone.Preview;
    return plan.Kind === 'Phone' ? (
      <section className="job-receipt phone-preview">
        <p>
          {t('devicePhoneReceipt')} {t(phoneActions[plan.Phone.Action])} · {plan.Phone.Package} ·{' '}
          {plan.Phone.PhoneId.slice(0, 8)}
        </p>
      </section>
    ) : null;
  }
  if (receipt.Kind === 'Mail')
    return receipt.Mail.Preview.Kind === 'Mail' ? (
      <MailPreviewView mail={receipt.Mail.Preview.Mail} t={t} sent />
    ) : (
      <ToolPreviewView preview={receipt.Mail.Preview} t={t} />
    );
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
  if (receipt.Kind === 'Patch')
    return (
      <section className="file-receipt">
        <h4>{t('fileReceipt')}</h4>
        <ul>
          {receipt.Patch.Files.map((file) => (
            <li key={file.Path}>
              <code>{file.Path}</code> ·{' '}
              {t(
                file.Outcome === 'Created'
                  ? 'patchCreated'
                  : file.Outcome === 'Deleted'
                    ? 'patchDeleted'
                    : 'patchEdited',
              )}
            </li>
          ))}
        </ul>
      </section>
    );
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
        {c.Process ? (
          <>
            {t('processId')}: <code>{c.Process}</code> · {t('processRunning')}
          </>
        ) : (
          <>
            {t('commandExit')}: <code>{c.ExitCode ?? '∅'}</code> · {t('commandSignal')}: <code>{c.Signal ?? '∅'}</code>
          </>
        )}{' '}
        · {t('commandDuration')}: <code>{c.DurationMs}</code>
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
