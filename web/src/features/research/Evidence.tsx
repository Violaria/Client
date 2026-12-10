import { useMemo, useState } from 'react';
import type { MemoryArchiveDefinition, ResearchCallReceipt } from '@armillary/protocol';
import { supports } from '../../api.ts';
import type { Api } from '../../api.ts';
import { formatDate, type Translate } from '../../l10n.ts';
import { Artifacts } from '../capabilities/Artifacts.tsx';
import { Collection, archives, readEvidence, sourceUrl, type Evidence } from './evidence.ts';
import { Select } from '../../app/Select.tsx';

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
            {t('researchRetrievedAt')}: {formatDate(evidence.value.retrievedAt)}
          </p>
          {evidence.value.truncated && <p>{t('researchTruncated')}</p>}
          {evidence.kind === 'search' ? (
            <>
              <p>
                {evidence.value.provider} · {evidence.value.instance.id}@{evidence.value.instance.revision}
              </p>
              <ol>
                {evidence.value.results.map((hit, i) => (
                  <li key={i}>
                    <strong>{hit.title}</strong>
                    <p>
                      <Link url={hit.url} />
                    </p>
                    <pre>{hit.snippet}</pre>
                  </li>
                ))}
              </ol>
              {evidence.value.partialErrors.length > 0 && (
                <details open>
                  <summary>{t('researchPartialErrors')}</summary>
                  <pre>{JSON.stringify(evidence.value.partialErrors, null, 2)}</pre>
                </details>
              )}
              <Artifacts api={api} session={session} items={[evidence.value.native]} t={t} report={report} />
            </>
          ) : (
            <>
              <p>
                {t('researchOriginalUrl')}: <Link url={evidence.value.originalUrl} />
              </p>
              <p>
                {t('researchFinalUrl')}: <Link url={evidence.value.finalUrl} />
              </p>
              <p>
                HTTP {evidence.value.status} · {evidence.value.mediaType} · {evidence.value.parser}
              </p>
              {evidence.value.unsupportedReason && <p>{evidence.value.unsupportedReason}</p>}
              <p>
                {t('researchTextRange')}: {evidence.value.text.start}–{evidence.value.text.end}
              </p>
              <pre>{evidence.value.text.text}</pre>
              <Artifacts
                api={api}
                session={session}
                items={[evidence.value.raw, ...(evidence.value.textArtifact ? [evidence.value.textArtifact] : [])]}
                t={t}
                report={report}
              />
              {supports(api, 'researchCollection') &&
                evidence.value.status >= 200 &&
                evidence.value.status < 300 &&
                !evidence.value.unsupportedReason &&
                evidence.value.textArtifact &&
                evidence.value.text.text && (
                  <Collect
                    key={`${api.hostId}:${session}:${receipt.evidence.id}`}
                    api={api}
                    session={session}
                    evidence={receipt.evidence.id}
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
      if (values[0]) setSelected(`${values[0].id}@${values[0].revision}`);
    } catch (error) {
      report(error);
    } finally {
      setBusy(false);
    }
  }
  async function submit() {
    setBusy(true);
    try {
      const archive = items?.find((v) => `${v.id}@${v.revision}` === selected);
      await state.collection!.send(
        saved ? undefined : archive ? { id: archive.id, revision: archive.revision } : undefined,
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
          {saved.receipt.source.sourceId}@{saved.receipt.source.revision}
        </code>
      </p>
    );
  return (
    <section>
      {saved ? (
        <>
          <p>
            {t('researchCollectPending')} · {saved.input.archive.id}@{saved.input.archive.revision}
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
                <option key={`${v.id}@${v.revision}`} value={`${v.id}@${v.revision}`}>
                  {v.id}@{v.revision} · {v.workspaceIds.join(', ')}
                </option>
              ))}
            </Select>
          </label>
          <button disabled={busy || !selected} onClick={() => void submit()}>
            {t('researchCollect')}
          </button>
          {!items.length && <p>{t('researchNoArchives')}</p>}
        </>
      ) : (
        <button disabled={busy} onClick={() => void prepare()}>
          {t('researchCollect')}
        </button>
      )}
    </section>
  );
}
