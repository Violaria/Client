import { CodeEditor } from '../../app/CodeEditor.tsx';
import { SidePanel } from '../../app/SidePanel.tsx';
import { toast } from '../../app/Toast.tsx';
import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { MEMORY_OPERATIONS } from '@armillary/protocol';
import { stateText, stateTone } from '../../l10n.ts';
import { supports } from '../../api.ts';
import { sourceKey } from './client.ts';
import type { Operation } from './client.ts';
import { Federation } from './Federation.tsx';
import { useMemory, useArchive } from './useMemory.ts';
import type { MemoryProps, ArchiveProps } from './useMemory.ts';
import { Select } from '../../app/Select.tsx';
export function Memory(props: MemoryProps) {
  const { t, report, submit } = props;
  const { archives, choice, setChoice, selectedWorkspace, setWorkspace, allowed, archive, access, client, supported } =
    useMemory(props);
  if (!supported)
    return (
      <main className="source-memory">
        <h1>{t('sourceMemoryTitle')}</h1>
        <p>{t('sourceMemoryUnsupported')}</p>
      </main>
    );
  return (
    <main className="source-memory">
      <header className="editor-head memory-head">
        <div className="editor-title">
          <h1>{t('sourceMemoryTitle')}</h1>
        </div>
        <div className="memory-selectors">
          <label>
            {t('sourceMemoryArchives')}
            <Select
              aria-label={t('sourceMemoryArchives')}
              value={choice}
              onChange={(event) => setChoice(event.target.value)}
            >
              {archives.map((entry) => (
                <option key={`${entry.id}@${entry.revision}`}>{`${entry.id}@${entry.revision}`}</option>
              ))}
            </Select>
          </label>
          <label>
            {t('workspace')}
            <Select
              aria-label={t('workspace')}
              value={selectedWorkspace}
              onChange={(event) => setWorkspace(event.target.value)}
            >
              {allowed.map((workspace) => (
                <option key={workspace}>{workspace}</option>
              ))}
            </Select>
          </label>
        </div>
      </header>
      {archive && (
        <aside className="driver-strip memory-facts">
          <dl className="driver-facts">
            <div>
              <dt>{t('sourceMemoryScope')}</dt>
              <dd>
                <code>
                  {archive.identity.authority}/{archive.identity.spaceId}
                </code>
              </dd>
            </div>
            <div>
              <dt>{t('sourceMemorySourceBytes')}</dt>
              <dd>{archive.maxSourceBytes.toLocaleString()}</dd>
            </div>
          </dl>
        </aside>
      )}
      {archive && access ? (
        <Archive
          key={`${choice}:${selectedWorkspace}`}
          client={client}
          access={access}
          archive={archive}
          t={t}
          report={report}
          submit={submit}
        />
      ) : (
        <p className="muted">{t('sourceMemoryEmpty')}</p>
      )}
    </main>
  );
}

/** A modal dialog that is open while `open` holds; closing it by Esc or the close button calls `close`. */
function Modal({
  open,
  close,
  title,
  t,
  className,
  children,
}: {
  open: boolean;
  close: () => void;
  title: ReactNode;
  t: ArchiveProps['t'];
  className?: string;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current;
    if (!dialog) return;
    if (open && !dialog.open) dialog.showModal();
    if (!open && dialog.open) dialog.close();
  }, [open]);
  return (
    <dialog ref={ref} className={className ? `memory-dialog ${className}` : 'memory-dialog'} onClose={close}>
      {open && (
        <>
          <header>
            <h2>{title}</h2>
            <button
              type="button"
              className="dialog-close"
              aria-label={t('dismiss')}
              title={t('dismiss')}
              onClick={close}
            >
              <svg viewBox="0 0 16 16" aria-hidden="true">
                <path d="M4 4l8 8M12 4l-8 8" />
              </svg>
            </button>
          </header>
          <div className="memory-dialog-body">{children}</div>
        </>
      )}
    </dialog>
  );
}

/** The state of an operation as a coloured tag. */
function State({ t, state }: { t: ArchiveProps['t']; state: string }) {
  const tone = stateTone(state);
  return <span className={tone ? `tag ${tone}` : 'tag'}>{stateText(t, state)}</span>;
}

/** A fraction of work done as a labelled bar. */
function Progress({ done, total, label }: { done: number; total: number; label: string }) {
  return (
    <div className="memory-progress">
      <span>{label}</span>
      <progress value={total ? done : 0} max={total || 1} />
      <small>
        {done} / {total}
      </small>
    </div>
  );
}

/** What every section of an archive reads: the translator, the error sink and the archive controller. */
interface Section {
  t: ArchiveProps['t'];
  report: ArchiveProps['report'];
  archive: ReturnType<typeof useArchive>;
}

/** The source versions of the archive, with reading, deletion and import of an original. */
function Sources({ t, report, archive }: Section) {
  const {
    sources,
    deleteSource,
    setDeleteSource,
    sourceId,
    setSourceId,
    text,
    setText,
    expected,
    setExpected,
    disabled,
    inventory,
    read,
    importText,
    remove,
    file,
  } = archive;
  const [importing, setImporting] = useState(false);
  return (
    <section className="memory-card" aria-labelledby="memory-sources">
      <header className="memory-card-head">
        <h2 id="memory-sources">{t('sourceMemorySources')}</h2>
        {sources && <span className="tag">{sources.items.length}</span>}
        <div className="memory-card-actions">
          <button type="button" className="quiet" onClick={() => void inventory().catch(report)}>
            {t('refresh')}
          </button>
          <button type="button" disabled={disabled} onClick={() => setImporting(true)}>
            {t('sourceMemoryImport')}
          </button>
        </div>
      </header>
      {!sources?.items.length && <p className="muted">{t('sourceMemoryEmpty')}</p>}
      {!!sources?.items.length && (
        <ul className="memory-list">
          {sources.items.map((version) => (
            <li className="memory-source" key={sourceKey(version.source)}>
              <div className="memory-row-main">
                <strong>{version.source.sourceId}</strong>
                <span className="tag">
                  {t('revision')} {version.source.revision}
                </span>
                <State t={t} state={version.state} />
                <small>{version.bytes.toLocaleString()} B</small>
              </div>
              <code className="memory-digest">{version.source.digest}</code>
              {version.provenance.origin && (
                <small className="muted">
                  {version.provenance.origin.authority}/{version.provenance.origin.spaceId}
                </small>
              )}
              <div className="memory-row-actions">
                <button
                  type="button"
                  className="quiet"
                  disabled={disabled || version.state === 'deleted'}
                  onClick={() => void read(version)}
                >
                  {t('sourceMemoryRead')}
                </button>
                <button
                  type="button"
                  className="quiet danger"
                  disabled={disabled || version.state === 'deleted'}
                  onClick={() => setDeleteSource(version)}
                >
                  {t('sourceMemoryDelete')}
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}
      {sources?.nextAfterId && (
        <button type="button" className="quiet" onClick={() => void inventory(sources.nextAfterId).catch(report)}>
          {t('sourceMemoryNext')}
        </button>
      )}
      <Modal
        open={!!deleteSource}
        close={() => setDeleteSource(null)}
        title={t('sourceMemoryDelete')}
        t={t}
        className="memory-confirm"
      >
        {deleteSource && <code>{sourceKey(deleteSource.source)}</code>}
        <footer className="memory-dialog-actions">
          <button type="button" className="quiet" onClick={() => setDeleteSource(null)}>
            {t('cancel')}
          </button>
          <button type="button" className="danger" disabled={disabled} onClick={() => void remove()}>
            {t('sourceMemoryDelete')}
          </button>
        </footer>
      </Modal>
      <Modal open={importing} close={() => setImporting(false)} title={t('sourceMemoryImport')} t={t}>
        <div className="memory-form">
          <label>
            {t('sourceMemorySourceId')}
            <input value={sourceId} onChange={(event) => setSourceId(event.target.value)} disabled={disabled} />
          </label>
          <label>
            {t('revision')}
            <input
              type="number"
              min="0"
              value={expected}
              onChange={(event) => setExpected(Number(event.target.value))}
              disabled={disabled}
            />
          </label>
          <label className="wide">
            {t('file')}
            <input
              type="file"
              accept="text/*,.md,.txt,.json"
              onChange={(event) => void file(event.target.files?.[0])}
              disabled={disabled}
            />
          </label>
          <label className="wide">
            {t('sourceMemoryOriginal')}
            <textarea value={text} rows={10} onChange={(event) => setText(event.target.value)} disabled={disabled} />
          </label>
        </div>
        <footer className="memory-dialog-actions">
          <button type="button" className="quiet" onClick={() => setImporting(false)}>
            {t('cancel')}
          </button>
          <button
            type="button"
            className="primary"
            disabled={disabled || !sourceId || !text}
            onClick={() => void importText().then((done) => done && setImporting(false))}
          >
            {t('sourceMemoryImport')}
          </button>
        </footer>
      </Modal>
    </section>
  );
}

/** Index generations and captures of the archive with their progress and lease commands. */
function IndexStatus({ t, report, archive }: Section) {
  const { captures, indexes, rebuild, setRebuild, disabled, mutate, build } = archive;
  const [rebuilding, setRebuilding] = useState(false);
  const published = indexes?.items.find((generation) => generation.id === indexes.publishedId);
  const lease = (item: { id: string; leaseEpoch: number }) => ({ lease: { id: item.id, leaseEpoch: item.leaseEpoch } });
  return (
    <section className="memory-card memory-status" aria-labelledby="memory-status">
      <header className="memory-card-head">
        <h2 id="memory-status">{t('sourceMemoryStatus')}</h2>
        <div className="memory-card-actions">
          <button
            type="button"
            className="quiet"
            disabled={disabled}
            onClick={() => void mutate('indexes/inspect', {}).catch(report)}
          >
            {t('sourceMemoryInspect')}
          </button>
          <button
            type="button"
            className="quiet"
            disabled={disabled}
            onClick={() => void mutate('indexes/cleanup', {}).catch(report)}
          >
            {t('sourceMemoryCleanup')}
          </button>
          <button type="button" disabled={disabled} onClick={() => setRebuilding(true)}>
            {t('sourceMemoryRebuild')}
          </button>
        </div>
      </header>
      <div className="overview-tiles memory-tiles">
        <div className="overview-tile">
          <span>{t('sourceMemorySourceWatermark')}</span>
          <strong>{indexes?.sourceWatermark ?? '—'}</strong>
        </div>
        <div className="overview-tile">
          <span>{t('sourceMemoryIndexWatermark')}</span>
          <strong>{indexes ? (published?.watermark ?? 0) : '—'}</strong>
        </div>
        <div className="overview-tile">
          <span>{t('sourceMemoryIndexes')}</span>
          <strong>{indexes?.items.length ?? '—'}</strong>
        </div>
        <div className="overview-tile">
          <span>{t('sourceMemoryCaptures')}</span>
          <strong>{captures?.items.length ?? '—'}</strong>
        </div>
      </div>
      {!!indexes?.items.length && (
        <ul className="memory-list">
          {indexes.items.map((generation) => (
            <li className="memory-generation" key={generation.id}>
              <div className="memory-row-main">
                <code>{generation.id}</code>
                <State t={t} state={generation.state} />
                {generation.id === indexes.publishedId && (
                  <span className="tag good">{t('sourceMemoryPublished')}</span>
                )}
                {generation.errorCode && <code className="memory-error">{generation.errorCode}</code>}
              </div>
              <div className="memory-progress-pair">
                <Progress
                  label={t('sourceMemorySources')}
                  done={generation.preparedSources}
                  total={generation.sourceCount}
                />
                <Progress
                  label={t('sourceMemoryChunks')}
                  done={generation.writtenChunks}
                  total={generation.chunkCount}
                />
              </div>
              <div className="memory-row-actions">
                <details className="memory-detail">
                  <summary>{t('details')}</summary>
                  <pre>{JSON.stringify(generation.embedding ?? {}, null, 2)}</pre>
                </details>
                {(generation.state === 'failed' || (generation.state === 'pending' && generation.errorCode)) && (
                  <button
                    type="button"
                    className="quiet"
                    disabled={disabled}
                    onClick={() => void mutate('indexes/retry', lease(generation)).catch(report)}
                  >
                    {t('retry')}
                  </button>
                )}
                {['pending', 'running', 'failed'].includes(generation.state) && (
                  <button
                    type="button"
                    className="quiet"
                    disabled={disabled}
                    onClick={() => void mutate('indexes/cancel', lease(generation)).catch(report)}
                  >
                    {t('cancel')}
                  </button>
                )}
              </div>
            </li>
          ))}
        </ul>
      )}
      {!!captures?.items.length && (
        <>
          <h3>{t('sourceMemoryCaptures')}</h3>
          <ul className="memory-list">
            {captures.items.map((capture) => (
              <li className="memory-capture" key={capture.id}>
                <div className="memory-row-main">
                  <code>{capture.id}</code>
                  <State t={t} state={capture.state} />
                  {capture.errorCode && <code className="memory-error">{capture.errorCode}</code>}
                </div>
                <div className="memory-row-actions">
                  {capture.state === 'failed' && (
                    <button
                      type="button"
                      className="quiet"
                      disabled={disabled}
                      onClick={() => void mutate('captures/retry', lease(capture)).catch(report)}
                    >
                      {t('retry')}
                    </button>
                  )}
                  {['pending', 'running', 'failed'].includes(capture.state) && (
                    <button
                      type="button"
                      className="quiet"
                      disabled={disabled}
                      onClick={() => void mutate('captures/cancel', lease(capture)).catch(report)}
                    >
                      {t('cancel')}
                    </button>
                  )}
                </div>
              </li>
            ))}
          </ul>
        </>
      )}
      <Modal open={rebuilding} close={() => setRebuilding(false)} title={t('sourceMemoryRebuild')} t={t}>
        <label className="memory-form-field">
          {t('sourceMemoryRebuildPlan')}
          <CodeEditor value={rebuild} onChange={setRebuild} disabled={disabled} rows={10} t={t} />
        </label>
        <footer className="memory-dialog-actions">
          <button type="button" className="quiet" onClick={() => setRebuilding(false)}>
            {t('cancel')}
          </button>
          <button
            type="button"
            className="primary"
            disabled={disabled}
            onClick={() => void build().then((done) => done && setRebuilding(false))}
          >
            {t('sourceMemoryRebuild')}
          </button>
        </footer>
      </Modal>
    </section>
  );
}

/** A recall query with its stages and the page of cited results. */
function Search({ t, archive }: Section) {
  const { query, setQuery, plan, setPlan, queryState, page, disabled, search, nextQuery, citation, queryAction } =
    archive;
  return (
    <section className="memory-card" aria-labelledby="memory-search">
      <header className="memory-card-head">
        <h2 id="memory-search">{t('sourceMemorySearch')}</h2>
        {queryState && <State t={t} state={queryState.state} />}
      </header>
      <form
        className="memory-query"
        onSubmit={(event) => {
          event.preventDefault();
          if (query.trim()) void search();
        }}
      >
        <input
          value={query}
          aria-label={t('sourceMemoryQuery')}
          placeholder={t('sourceMemoryQuery')}
          onChange={(event) => setQuery(event.target.value)}
          disabled={disabled}
        />
        <button type="submit" className="primary" disabled={disabled || !query.trim()}>
          {t('sourceMemorySearch')}
        </button>
      </form>
      <details className="memory-detail">
        <summary>{t('sourceMemoryPlan')}</summary>
        <CodeEditor value={plan} onChange={setPlan} disabled={disabled} rows={8} label={t('sourceMemoryPlan')} t={t} />
      </details>
      {queryState && (queryState.errorCode || ['pending', 'running', 'failed'].includes(queryState.state)) && (
        <div className="memory-row-actions">
          <code>{queryState.id}</code>
          {queryState.errorCode && <code className="memory-error">{queryState.errorCode}</code>}
          {['pending', 'running', 'failed'].includes(queryState.state) && (
            <button
              type="button"
              className="quiet"
              disabled={disabled}
              onClick={() => void queryAction('queries/cancel')}
            >
              {t('cancel')}
            </button>
          )}
          {queryState.state === 'failed' && (
            <button
              type="button"
              className="quiet"
              disabled={disabled}
              onClick={() => void queryAction('queries/retry')}
            >
              {t('retry')}
            </button>
          )}
        </div>
      )}
      {page && (
        <>
          <ul className="chips memory-stages">
            <li className="chip">
              {t('sourceMemorySourceWatermark')} {page.receipt.sourceWatermark}
            </li>
            <li className="chip">
              {t('sourceMemoryIndexWatermark')} {page.receipt.indexWatermark}
            </li>
            {page.receipt.stages.map((stage) => (
              <li className="chip" key={stage.name} title={stage.reason ?? undefined}>
                {stage.name} · {stateText(t, stage.state)} · {stage.candidateCount}
              </li>
            ))}
          </ul>
          {(page.withheld > 0 || page.receipt.truncated) && (
            <p className="muted">
              {t('sourceMemoryWithheld', {
                withheld: String(page.withheld),
                truncated: String(page.receipt.truncated),
              })}
            </p>
          )}
          {!page.items.length && <p className="muted">{t('sourceMemoryEmpty')}</p>}
          <ul className="memory-list">
            {page.items.map((item, i) => (
              <li
                className="memory-source memory-hit"
                key={`${sourceKey(item.citation.source)}:${item.citation.range.start}`}
              >
                <div className="memory-row-main">
                  <code>{sourceKey(item.citation.source)}</code>
                  <small>
                    {item.citation.range.start}–{item.citation.range.end}
                  </small>
                </div>
                <pre>{item.content}</pre>
                <div className="memory-row-actions">
                  <button type="button" className="quiet" onClick={() => void citation(i)}>
                    {t('sourceMemoryRead')}
                  </button>
                </div>
              </li>
            ))}
          </ul>
          {page.nextOffset !== undefined && (
            <button type="button" className="quiet" onClick={() => void nextQuery()}>
              {t('sourceMemoryNext')}
            </button>
          )}
        </>
      )}
    </section>
  );
}

/** Any registered memory operation, sent with a hand-written request. */
function AdvancedCall({ t, archive, client }: Section & { client: ArchiveProps['client'] }) {
  const { operation, setOperation, advanced, setAdvanced, disabled, advancedCall } = archive;
  return (
    <div className="memory-advanced">
      <label>
        {t('sourceMemoryOperation')}
        <Select
          value={operation}
          onChange={(event) => setOperation(event.target.value as Operation)}
          disabled={disabled}
        >
          {MEMORY_OPERATIONS.filter(
            (row) => !row[0].startsWith('federation/') || supports(client.api, 'sourceMemoryFederation'),
          ).map((row) => (
            <option key={row[0]}>{row[0]}</option>
          ))}
        </Select>
      </label>
      <CodeEditor value={advanced} onChange={setAdvanced} disabled={disabled} rows={8} t={t} />
      <div className="memory-row-actions">
        <button type="button" disabled={disabled} onClick={() => void advancedCall()}>
          {t('sourceMemoryCall')}
        </button>
      </div>
    </div>
  );
}

function Archive(props: ArchiveProps) {
  const { client, access, t, report, submit } = props;
  const archive = useArchive(props);
  const { busy, pending, pendingOperation, retry, receipt, original, setOriginal, mutate, disabled } = archive;
  const section: Section = { t, report, archive };
  useEffect(() => {
    if (receipt !== null)
      toast(t('operationCompleted'), 'good', {
        detail: (
          <details>
            <summary>{t('details')}</summary>
            <pre>{JSON.stringify(receipt, null, 2)}</pre>
          </details>
        ),
      });
  }, [receipt]);
  const federation = supports(client.api, 'sourceMemoryFederation');
  return (
    <>
      {pending && (
        <aside className="banner wait" role="status">
          <p>
            {t('sourceMemoryPending')} <code>{pendingOperation}</code>
          </p>
          <button type="button" disabled={busy} onClick={() => void retry()}>
            {t('sourceMemoryRetry')}
          </button>
        </aside>
      )}
      <div className="memory-grid">
        <Sources {...section} />
        <Search {...section} />
      </div>
      <IndexStatus {...section} />
      <section className="memory-card memory-maintenance" aria-labelledby="memory-maintenance">
        <header className="memory-card-head">
          <h2 id="memory-maintenance">{t('sourceMemoryMaintenance')}</h2>
        </header>
        <SidePanel
          label={t('sourceMemoryMaintenance')}
          panels={[
            ...(federation
              ? [
                  {
                    key: 'transfer',
                    label: t('sourceMemoryTransfer'),
                    content: (
                      <Federation
                        client={client}
                        access={access}
                        t={t}
                        report={report}
                        mutate={mutate}
                        disabled={disabled}
                        submit={submit}
                      />
                    ),
                  },
                ]
              : []),
            {
              key: 'advanced',
              label: t('sourceMemoryAdvanced'),
              content: <AdvancedCall {...section} client={client} />,
            },
          ]}
        />
      </section>
      <Modal
        open={original !== null}
        close={() => setOriginal(null)}
        title={t('sourceMemoryOriginal')}
        t={t}
        className="memory-original"
      >
        <pre>{original}</pre>
      </Modal>
    </>
  );
}
