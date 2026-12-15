import { useMemo, useState } from 'react';
import type { MemoryArchiveDefinition, ResearchCallReceipt } from '@armillary/protocol';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { formatDate, type Translate } from '../../l10n.ts';
import { Artifacts } from '../capabilities/Artifacts.tsx';
import { Collection, archives, readEvidence, sourceUrl, type Evidence } from './evidence.ts';
import { Select } from '../../app/Select.tsx';
import { Vacant } from '../../app/Placeholder.tsx';

function Link({ url }: { url: string }) {
  const href = sourceUrl(url);
  return href ? (
    <a href={href} target="_blank" rel="noopener noreferrer" referrerPolicy="no-referrer">
      {url}
    </a>
  ) : (
    <span>{url}</span>
  );
}
export function ResearchEvidence({
  api,
  session,
  receipt,
  t,
  report,
}: {
  api: Api;
  session: string;
  receipt: ResearchCallReceipt;
  t: Translate;
  report: (e: unknown) => void;
}) {
  const [evidence, setEvidence] = useState<Evidence | null>(null),
    [busy, setBusy] = useState(false);
  async function inspect() {
    setBusy(true);
    try {
      setEvidence(await readEvidence(api, session, receipt));
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="research-evidence">
      <button disabled={busy} onClick={() => void inspect()}>
        {t(busy ? 'loading' : 'researchInspect')}
      </button>
      {evidence && (
        <>
          <p>
            {t('researchRetrievedAt')}: {formatDate(evidence.value.RetrievedAt)}
          </p>
          {evidence.value.Truncated && <p>{t('researchTruncated')}</p>}
          {evidence.kind === 'search' ? (
            <>
              <p>
                {evidence.value.Provider} · {evidence.value.Instance.Id}@{evidence.value.Instance.Revision}
              </p>
              <ol>
                {evidence.value.Results.map((hit, i) => (
                  <li key={i}>
                    <strong>{hit.Title}</strong>
                    <p>
                      <Link url={hit.Url} />
                    </p>
                    <pre>{hit.Snippet}</pre>
                  </li>
                ))}
              </ol>
              {evidence.value.PartialErrors.length > 0 && (
                <details open>
                  <summary>{t('researchPartialErrors')}</summary>
                  <pre>{JSON.stringify(evidence.value.PartialErrors, null, 2)}</pre>
                </details>
              )}
              <Artifacts api={api} session={session} items={[evidence.value.Native]} t={t} report={report} />
            </>
          ) : (
            <>
              <p>
                {t('researchOriginalUrl')}: <Link url={evidence.value.OriginalUrl} />
              </p>
              <p>
                {t('researchFinalUrl')}: <Link url={evidence.value.FinalUrl} />
              </p>
              <p>
                HTTP {evidence.value.Status} · {evidence.value.MediaType} · {evidence.value.Parser}
              </p>
              {evidence.value.UnsupportedReason && <p>{evidence.value.UnsupportedReason}</p>}
              <p>
                {t('researchTextRange')}: {evidence.value.Text.Start}–{evidence.value.Text.End}
              </p>
              <pre>{evidence.value.Text.Text}</pre>
              <Artifacts
                api={api}
                session={session}
                items={[evidence.value.Raw, ...(evidence.value.TextArtifact ? [evidence.value.TextArtifact] : [])]}
                t={t}
                report={report}
              />
              {supports(api, 'ResearchCollection') &&
                evidence.value.Status >= 200 &&
                evidence.value.Status < 300 &&
                !evidence.value.UnsupportedReason &&
                evidence.value.TextArtifact &&
                evidence.value.Text.Text && (
                  <Collect
                    key={`${api.hostId}:${session}:${receipt.Evidence.Id}`}
                    api={api}
                    session={session}
                    evidence={receipt.Evidence.Id}
                    t={t}
                    report={report}
                  />
                )}
            </>
          )}
        </>
      )}
    </section>
  );
}
function Collect({
  api,
  session,
  evidence,
  t,
  report,
}: {
  api: Api;
  session: string;
  evidence: string;
  t: Translate;
  report: (e: unknown) => void;
}) {
  const state = useMemo(() => {
    try {
      const collection = new Collection(sessionStorage, api, session, evidence);
      collection.saved();
      return { collection };
    } catch (error) {
      return { error };
    }
  }, [api, session, evidence]);
  const [items, setItems] = useState<MemoryArchiveDefinition[] | null>(null),
    [selected, setSelected] = useState(''),
    [busy, setBusy] = useState(false),
    [, render] = useState(0);
  let saved: ReturnType<Collection['saved']> = null;
  try {
    // Without a collection the storage fault in `state.error` is offered below instead of the form.
    saved = state.collection?.saved() ?? null;
  } catch (error) {
    return <button onClick={() => report(error)}>{t('submissionStorage')}</button>;
  }
  async function prepare() {
    setBusy(true);
    try {
      const values = await archives(api);
      setItems(values);
      if (values[0]) setSelected(`${values[0].Id}@${values[0].Revision}`);
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  }
  async function submit() {
    setBusy(true);
    try {
      const archive = items?.find((v) => `${v.Id}@${v.Revision}` === selected);
      await state.collection!.send(
        saved ? undefined : archive ? { Id: archive.Id, Revision: archive.Revision } : undefined,
      );
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
      render((n) => n + 1);
    }
  }
  if (state.error) return <button onClick={() => report(state.error)}>{t('submissionStorage')}</button>;
  if (saved?.receipt)
    return (
      <p>
        {t('researchCollected')}:{' '}
        <code>
          {saved.receipt.Source.SourceId}@{saved.receipt.Source.Revision}
        </code>
      </p>
    );
  return (
    <section>
      {saved ? (
        <>
          <p>
            {t('researchCollectPending')} · {saved.input.Archive.Id}@{saved.input.Archive.Revision}
          </p>
          <button disabled={busy} onClick={() => void submit()}>
            {t('retrySubmission')}
          </button>
        </>
      ) : items ? (
        <>
          <label>
            {t('sourceMemoryArchives')}
            <Select disabled={busy} value={selected} onChange={(e) => setSelected(e.target.value)}>
              {items.map((v) => (
                <option key={`${v.Id}@${v.Revision}`} value={`${v.Id}@${v.Revision}`}>
                  {v.Id}@{v.Revision} · {v.WorkspaceIds.join(', ')}
                </option>
              ))}
            </Select>
          </label>
          <button disabled={busy || !selected} onClick={() => void submit()}>
            {t('researchCollect')}
          </button>
          {!items.length && <Vacant icon="database" label={t('researchNoArchives')} />}
        </>
      ) : (
        <button disabled={busy} onClick={() => void prepare()}>
          {t('researchCollect')}
        </button>
      )}
    </section>
  );
}
