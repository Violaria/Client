import { useEffect, useRef, useState, type ReactNode } from 'react';
import { MemoryOperations } from '@armillary/protocol';
import type {
  MemoryEntryKind,
  MemoryEntryState,
  MemoryEvidenceSnippet,
  MemorySourceActor,
  MemorySourceDocument,
  MemorySourceKind,
  MemorySourceRef,
} from '@armillary/protocol';
import { supports } from '../../api.ts';
import { CodeEditor } from '../../app/CodeEditor.tsx';
import { confirmAction } from '../../app/Confirm.tsx';
import { Icon, Menu, type IconName } from '../../app/Menu.tsx';
import { Select } from '../../app/Select.tsx';
import { toast } from '../../app/Toast.tsx';
import { stateText } from '../../l10n.ts';
import { Markdown } from '../conversation/Markdown.tsx';
import { Fact, Fold, Group, Identifier, Meter, OpenRow, Segments } from '../inspector/parts.tsx';
import { sourceKey } from './client.ts';
import type { Operation } from './client.ts';
import { Federation } from './Federation.tsx';
import {
  brief,
  notice,
  onShelf,
  shelves,
  sourceIcon,
  sourceName,
  toolCall,
  type Notice,
  type Shelf,
} from './glance.ts';
import { useMemory, useArchive } from './useMemory.ts';
import type { MemoryProps, ArchiveProps } from './useMemory.ts';
import { Vacant, Waiting } from '../../app/Placeholder.tsx';

/** Which entries the Entries shelf lists. */
type EntryFilter = 'All' | 'Lesson' | 'Review';
const entryFilterNames = {
  Lesson: 'memoryLessons',
  Review: 'memoryReview',
} as const satisfies Record<Exclude<EntryFilter, 'All'>, string>;
function entryShown(filter: EntryFilter, state?: MemoryEntryState) {
  return filter === 'All' || (filter === 'Lesson' ? state?.Kind === 'Lesson' : !!state?.Review);
}
/** An entry's date as the console shows it. */
function day(time?: string) {
  return time ? new Date(time).toLocaleDateString() : '';
}

const shelfNames = {
  Entries: 'memoryEntries',
  Documents: 'mapToolsFiles',
  Records: 'memoryRecords',
} as const satisfies Record<Shelf, string>;

/** What the Host remembers: what was said in Sessions, what tools returned, and the texts imported. */
export function Memory(props: MemoryProps) {
  const { t, report, submit, sessions, openSession } = props;
  const { archives, choice, setChoice, selectedWorkspace, setWorkspace, allowed, archive, access, client, supported } =
    useMemory(props);
  const choices = (
    <>
      {archives.length > 1 && (
        <Select
          aria-label={t('sourceMemoryArchives')}
          value={choice}
          onChange={(event) => setChoice(event.target.value)}
        >
          {archives.map(({ Id: id }) => (
            <option key={id}>{id}</option>
          ))}
        </Select>
      )}
      {allowed.length > 1 && (
        <Select
          aria-label={t('workspace')}
          value={selectedWorkspace}
          onChange={(event) => setWorkspace(event.target.value)}
        >
          {allowed.map((workspace) => (
            <option key={workspace}>{workspace}</option>
          ))}
        </Select>
      )}
    </>
  );
  return (
    <main className="memory-desk">
      {archive && access ? (
        <Archive
          key={`${choice}:${selectedWorkspace}`}
          client={client}
          access={access}
          archive={archive}
          t={t}
          report={report}
          submit={submit}
          sessions={sessions}
          openSession={openSession}
          choices={choices}
        />
      ) : (
        <>
          <header className="memory-head">
            <h1>{t('recallTitle')}</h1>
            {choices}
          </header>
          <Nothing>{t(supported ? 'sourceMemoryEmpty' : 'sourceMemoryUnsupported')}</Nothing>
        </>
      )}
    </main>
  );
}

function Nothing({ children }: { children: ReactNode }) {
  return (
    <div className="vacant" role="note" aria-label={String(children)} title={String(children)}>
      <Icon name="memory" />
    </div>
  );
}

/** A modal dialog that is open while `open` holds; closing it by Esc or the close button calls `close`. */
function Modal({
  open,
  close,
  title,
  t,
  children,
}: {
  open: boolean;
  close: () => void;
  title: ReactNode;
  t: ArchiveProps['t'];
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
    <dialog ref={ref} className="memory-dialog" onClose={close}>
      {open && (
        <>
          <header>
            <h2>{title}</h2>
            <button
              type="button"
              className="icon-button"
              aria-label={t('dismiss')}
              title={t('dismiss')}
              onClick={close}
            >
              <Icon name="close" />
            </button>
          </header>
          <div className="memory-dialog-body">{children}</div>
        </>
      )}
    </dialog>
  );
}

/** What every part of an archive reads: the translator, the error sink and the archive controller. */
interface Part {
  t: ArchiveProps['t'];
  report: ArchiveProps['report'];
  archive: ReturnType<typeof useArchive>;
}

/** Whether what is remembered can be searched, with the commands that see to it. */
function IndexStatus({ t, report, archive }: Part) {
  const { captures, indexes, disabled, mutate, build } = archive;
  if (!indexes) return null;
  const published = indexes.Items.find((generation) => generation.Id === indexes.PublishedId);
  const latest = indexes.Items[0];
  const running = indexes.Items.find(({ State: state }) => state === 'Pending' || state === 'Running');
  const current = published?.Watermark === indexes.SourceWatermark;
  const failed = !current && latest?.State === 'Failed' ? latest : undefined;
  const lost = captures?.Items.filter((capture) => capture.State === 'Failed') ?? [];
  const tone = failed || lost.length ? 'bad' : current ? 'good' : running ? 'run' : 'wait';
  const said = {
    bad: 'recallIndexFailed',
    good: 'recallIndexed',
    run: 'recallIndexing',
    wait: 'recallIndexBehind',
  } as const;
  const lease = (item: { Id: string; LeaseEpoch: number }) => ({ Lease: { Id: item.Id, LeaseEpoch: item.LeaseEpoch } });
  const send = (operation: Operation, extra: Record<string, unknown>) => void mutate(operation, extra).catch(report);
  return (
    <Menu
      panel
      label={t('sourceMemoryStatus')}
      className="memory-status"
      content={
        <div className="memory-status-panel">
          <dl className="memory-readings">
            <div>
              <dt>{t('recallEntries')}</dt>
              <dd>{(published?.SourceCount ?? 0).toLocaleString()}</dd>
            </div>
            <div>
              <dt>{t('sourceMemoryChunks')}</dt>
              <dd>{(published?.ChunkCount ?? 0).toLocaleString()}</dd>
            </div>
          </dl>
          {running && (
            <Meter
              label={t('recallIndexing')}
              used={running.WrittenChunks}
              limit={running.ChunkCount}
              text={`${running.WrittenChunks} / ${running.ChunkCount}`}
            />
          )}
          {failed && (
            <div className="memory-fault">
              <code>{failed.ErrorCode}</code>
              <button type="button" disabled={disabled} onClick={() => send('Indexes/Retry', lease(failed))}>
                {t('retry')}
              </button>
            </div>
          )}
          {lost.map((capture) => (
            <div className="memory-fault" key={capture.Id}>
              <span>
                {t('recallCaptureFailed')} <code>{capture.ErrorCode}</code>
              </span>
              <button type="button" disabled={disabled} onClick={() => send('Captures/Retry', lease(capture))}>
                {t('retry')}
              </button>
            </div>
          ))}
          <div className="memory-upkeep">
            <button type="button" disabled={disabled} onClick={() => void build()}>
              {t('sourceMemoryRebuild')}
            </button>
            <button type="button" disabled={disabled} onClick={() => send('Indexes/Inspect', {})}>
              {t('sourceMemoryInspect')}
            </button>
            <button type="button" disabled={disabled} onClick={() => send('Indexes/Cleanup', {})}>
              {t('sourceMemoryCleanup')}
            </button>
            {running && (
              <button type="button" disabled={disabled} onClick={() => send('Indexes/Cancel', lease(running))}>
                {t('confirmCancel')}
              </button>
            )}
          </div>
        </div>
      }
    >
      <span>
        <i className={`state-dot ${tone}`} aria-hidden="true" />
        {t(said[tone])}
      </span>
    </Menu>
  );
}

/** Reads the original of a source once the row that shows it is in sight. */
function useOriginal(
  { archive, report }: Part,
  source: MemorySourceRef | undefined,
  row?: { current: Element | null },
) {
  const { read } = archive;
  const key = source && sourceKey(source);
  const [found, setFound] = useState<{ key: string; document: MemorySourceDocument | null }>();
  useEffect(() => {
    if (!source || !key) return;
    let live = true;
    const load = () =>
      void read(source)
        .then((document) => live && setFound({ key, document }))
        .catch(report);
    if (!row?.current) {
      load();
      return () => void (live = false);
    }
    const observer = new IntersectionObserver((entries) => {
      if (!entries.some((entry) => entry.isIntersecting)) return;
      observer.disconnect();
      load();
    });
    observer.observe(row.current);
    return () => {
      live = false;
      observer.disconnect();
    };
  }, [key, read, report]);
  return found?.key === key ? found?.document : undefined;
}

/** How a source shows in a row: by what it is called, if by anything, and how it begins. */
function glance(t: ArchiveProps['t'], of: { Kind: MemorySourceKind; Actor: MemorySourceActor }, content: string) {
  const icon = sourceIcon(of);
  const call = of.Kind === 'ToolResult' ? toolCall(content) : undefined;
  if (call) return { icon, title: call.name, text: brief(call.hint) };
  const told = of.Kind === 'Message' ? notice(content) : undefined;
  if (told)
    return {
      icon: told.of === 'Job' ? ('task' as const) : ('agent' as const),
      title: noticeName(t, told),
      text: brief(told.text),
    };
  return { icon, title: '', text: brief(content) };
}
function noticeName(t: ArchiveProps['t'], { of, state }: Notice) {
  return `${t('viewKind', { Kind: of })} · ${stateText(t, state)}`;
}

/** One remembered source: what kind it is and how it begins. */
function SourceRow({
  part,
  version,
  chosen,
  open,
}: {
  part: Part;
  version: MemorySourceDocument['Version'];
  chosen: boolean;
  open: () => void;
}) {
  const row = useRef<HTMLButtonElement>(null);
  const original = useOriginal(part, version.Source, row);
  const of = { Kind: version.Provenance.Kind, Actor: version.Actor };
  const shown = original ? glance(part.t, of, original.Content) : { icon: sourceIcon(of), title: '', text: '' };
  const entry = version.Entry;
  return (
    <Row
      reference={row}
      {...shown}
      icon={entry?.Review ? 'review' : entry?.Kind === 'Lesson' ? 'lesson' : shown.icon}
      title={shown.title || sourceName(version)}
      chosen={chosen}
      open={open}
      entry={entry}
      t={part.t}
    />
  );
}
function HitRow({
  t,
  hit,
  chosen,
  open,
}: {
  t: ArchiveProps['t'];
  hit: MemoryEvidenceSnippet;
  chosen: boolean;
  open: () => void;
}) {
  return <Row {...glance(t, hit, hit.Content)} chosen={chosen} open={open} />;
}
function Row({
  reference,
  icon,
  title,
  text,
  chosen,
  open,
  entry,
  t,
}: {
  reference?: React.Ref<HTMLButtonElement>;
  icon: IconName;
  title: string;
  text: string;
  chosen: boolean;
  open: () => void;
  entry?: MemoryEntryState;
  t?: ArchiveProps['t'];
}) {
  const verified = entry && (entry.Held > 0 || entry.Failed > 0);
  return (
    <button
      ref={reference}
      type="button"
      className="memory-row"
      aria-current={chosen || undefined}
      data-icon={icon}
      data-review={entry?.Review || undefined}
      onClick={open}
    >
      <Icon name={icon} />
      <span>
        {title && <strong>{title}</strong>}
        {text && <span>{text}</span>}
      </span>
      {verified && t && (
        <small
          className="entry-standing"
          title={t('memoryStanding', { Held: String(entry.Held), Failed: String(entry.Failed) })}
        >
          <b>✓{entry.Held}</b>
          {entry.Failed > 0 && <b data-failed>✗{entry.Failed}</b>}
        </small>
      )}
    </button>
  );
}

/** Reads on once the end of the list comes into sight. */
function Further({ again, read }: { again: unknown; read: () => void }) {
  const end = useRef<HTMLDivElement>(null);
  const latest = useRef(read);
  latest.current = read;
  useEffect(() => {
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting)) latest.current();
    });
    observer.observe(end.current!);
    return () => observer.disconnect();
  }, [again]);
  return <div ref={end} className="memory-further" aria-hidden="true" />;
}

/** The whole of one source, and where it came from. */
function Reader({
  part,
  source,
  sessions,
  openSession,
  back,
  removed,
  revise,
}: {
  part: Part;
  source: MemorySourceRef;
  sessions: ArchiveProps['sessions'];
  openSession: ArchiveProps['openSession'];
  back: () => void;
  removed: () => void;
  revise: (content: string) => void;
}) {
  const { t, archive } = part;
  const original = useOriginal(part, source);
  const version = original?.Version;
  const kind = version?.Provenance.Kind;
  const call = kind === 'ToolResult' && original ? toolCall(original.Content) : undefined;
  const told = kind === 'Message' && original ? notice(original.Content) : undefined;
  // The source list carries every later collection of the same text.
  const listed = archive.sources?.items.find((item) => item.Source.SourceId === source.SourceId);
  const provenances = version ? [version.Provenance, ...(listed?.LaterProvenances ?? [])] : [];
  const spokenIn = [...new Set(provenances.map((provenance) => provenance.SessionId))]
    .map((id) => sessions.find(({ Id }) => Id === id))
    .filter((found) => !!found);
  const name =
    (kind === 'CuratedNote' && t(listed?.Entry?.Kind === 'Lesson' ? 'memoryLesson' : 'memoryEntry')) ||
    call?.name ||
    (told && noticeName(t, told)) ||
    (version &&
      (sourceName(version) ||
        t(version.Actor === 'User' ? 'roleUser' : version.Actor === 'Tool' ? 'roleTool' : 'roleAssistant')));
  return (
    <article className="memory-reader">
      <header>
        <button
          type="button"
          className="icon-button memory-back"
          aria-label={t('inspectBack')}
          title={t('inspectBack')}
          onClick={back}
        >
          <Icon name="back" />
        </button>
        {version && kind && original && (
          <Icon
            name={
              listed?.Entry?.Kind === 'Lesson'
                ? 'lesson'
                : glance(t, { Kind: kind, Actor: version.Actor }, original.Content).icon
            }
          />
        )}
        <h2>{name}</h2>
        {version && kind === 'CuratedNote' && original && (
          <button
            type="button"
            className="icon-button"
            disabled={archive.disabled}
            aria-label={t('memoryEntryEdit')}
            title={t('memoryEntryEdit')}
            onClick={() => revise(original.Content)}
          >
            <Icon name="write" />
          </button>
        )}
        {version && (
          <button
            type="button"
            className="icon-button danger"
            disabled={archive.disabled}
            aria-label={t('inspectDelete')}
            title={t('inspectDelete')}
            onClick={async () => {
              const question = t('sourceMemoryDeleteConfirm', { Source: name ?? source.SourceId.slice(0, 16) });
              if (!(await confirmAction(question, t('inspectDelete')))) return;
              await archive.remove(version);
              removed();
            }}
          >
            <Icon name="trash" />
          </button>
        )}
      </header>
      <div className="memory-text">
        {original === undefined ? (
          <Waiting t={t} />
        ) : original === null ? (
          <p className="muted">{t('stateUnavailable')}</p>
        ) : call ? (
          <>
            {call.asked && <pre className="memory-asked">{call.asked}</pre>}
            {call.returned && <pre data-failed={call.failed || undefined}>{call.returned}</pre>}
          </>
        ) : told ? (
          <pre>{told.text || told.record}</pre>
        ) : kind === 'Message' && version?.Actor === 'User' ? (
          <p className="memory-said">{original.Content}</p>
        ) : (
          <Markdown text={original.Content} />
        )}
        {listed?.Entry && <EntryFacts t={t} state={listed.Entry} />}
        {version && (
          <footer>
            {spokenIn.length > 0 && (
              <Group>
                {spokenIn.map((session) => (
                  <OpenRow
                    key={session.Id}
                    icon="text"
                    title={session.Name || t('recallOpenSession')}
                    open={() => openSession(session.Id)}
                  />
                ))}
              </Group>
            )}
            <Fold label={t('recallDetails')}>
              <Group>
                <Fact label={t('revision')}>{source.Revision}</Fact>
                <Fact label={t('recallSize')}>{version.Bytes.toLocaleString()} B</Fact>
                <Fact label="SHA-256">
                  <Identifier value={source.Digest} t={t} />
                </Fact>
              </Group>
            </Fold>
          </footer>
        )}
      </div>
    </article>
  );
}

/** What an entry is and how well it held. */
function EntryFacts({ t, state }: { t: ArchiveProps['t']; state: MemoryEntryState }) {
  return (
    <Group>
      <Fact label={t('memoryEntryKind')}>
        {t(state.Kind === 'Lesson' ? 'memoryLesson' : 'memoryFact')}
        {state.Review && <em className="entry-review"> · {t('memoryReview')}</em>}
      </Fact>
      {state.Tools && state.Tools.length > 0 && (
        <Fact label={t('memoryEntryTools')}>
          {state.Tools.map((tool) => (
            <code key={tool}>{tool}</code>
          ))}
        </Fact>
      )}
      <Fact label={t('memoryEntryWritten')}>{day(state.CreatedAt)}</Fact>
      <Fact label={t('memoryEntryVerified')}>
        {state.VerifiedAt ? day(state.VerifiedAt) : '—'} ·{' '}
        {t('memoryStanding', { Held: String(state.Held), Failed: String(state.Failed) })}
      </Fact>
    </Group>
  );
}

/** The question asked of the archive, and how it is searched. */
function SearchField({ t, archive, left }: Part & { left: () => void }) {
  const { query, setQuery, plan, setPlan, queryState, page, disabled, search, leave } = archive;
  const searching = !!queryState || !!page;
  return (
    <form
      className="memory-search"
      role="search"
      onSubmit={(event) => {
        event.preventDefault();
        if (query.trim()) void search();
      }}
    >
      <Icon name="search" />
      <input
        value={query}
        aria-label={t('recallSearch')}
        placeholder={t('recallSearch')}
        onChange={(event) => setQuery(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === 'Escape' && searching) {
            leave();
            left();
          }
        }}
        disabled={disabled}
      />
      {searching && (
        <button
          type="button"
          className="icon-button"
          aria-label={t('dismiss')}
          title={t('dismiss')}
          onClick={() => {
            leave();
            left();
          }}
        >
          <Icon name="close" />
        </button>
      )}
      <Menu
        icon="tune"
        panel
        label={t('sourceMemoryPlan')}
        content={
          <CodeEditor
            value={plan}
            onChange={setPlan}
            disabled={disabled}
            rows={14}
            label={t('sourceMemoryPlan')}
            t={t}
          />
        }
      />
    </form>
  );
}

/** What a search found, and how it went. */
function Hits({ part, chosen, open }: { part: Part; chosen?: string; open: (source: MemorySourceRef) => void }) {
  const { t, archive } = part;
  const { queryState, page, disabled, queryAction, nextQuery } = archive;
  if (queryState?.State === 'Failed')
    return (
      <div className="memory-fault">
        <code>{queryState.ErrorCode}</code>
        <button type="button" disabled={disabled} onClick={() => void queryAction('Queries/Retry')}>
          {t('retry')}
        </button>
      </div>
    );
  if (!page)
    return queryState?.State === 'Cancelled' ? (
      <p className="muted memory-note" role="status">
        {stateText(t, queryState.State)}
      </p>
    ) : (
      <Waiting t={t} />
    );
  if (!page.Items.length) return <Vacant icon="search" label={t('recallNoHits')} />;
  return (
    <>
      {page.Items.map((hit) => (
        <HitRow
          key={`${sourceKey(hit.Citation.Source)}:${hit.Citation.Range.Start}`}
          t={t}
          hit={hit}
          chosen={chosen === sourceKey(hit.Citation.Source)}
          open={() => open(hit.Citation.Source)}
        />
      ))}
      {page.NextOffset !== undefined && <Further again={page.NextOffset} read={() => void nextQuery()} />}
    </>
  );
}

/** Writes one memory entry, or a corrected one in place of `replaces`. */
function EntryEditor({
  t,
  archive,
  initial,
  replaces,
  close,
  state,
}: Part & {
  initial: string;
  replaces?: MemorySourceRef;
  state?: MemoryEntryState;
  close: (written?: MemorySourceRef) => void;
}) {
  const [text, setText] = useState(initial);
  const [kind, setKind] = useState<MemoryEntryKind>(state?.Kind ?? 'Fact');
  const [tools, setTools] = useState((state?.Tools ?? []).join(', '));
  const content = text.trim();
  const bytes = new TextEncoder().encode(content).length;
  const named = [...new Set(tools.split(/[,\s]+/).filter(Boolean))].slice(0, 8);
  const unchanged =
    content === initial.trim() && kind === (state?.Kind ?? 'Fact') && named.join() === (state?.Tools ?? []).join();
  return (
    <>
      <Segments
        label={t('memoryEntryKind')}
        items={[
          ['Fact', t('memoryFact')],
          ['Lesson', t('memoryLesson')],
        ]}
        value={kind}
        choose={setKind}
      />
      <label>
        {t('memoryEntry')}
        <textarea
          value={text}
          rows={6}
          autoFocus
          onChange={(event) => setText(event.target.value)}
          disabled={archive.disabled}
        />
      </label>
      <p className="muted" data-failed={bytes > 2048 || undefined}>
        {bytes.toLocaleString()} / 2,048 B
      </p>
      {kind === 'Lesson' && (
        <label>
          {t('memoryEntryTools')}
          <input
            value={tools}
            placeholder="Shell, ApplyPatch"
            onChange={(event) => setTools(event.target.value)}
            disabled={archive.disabled}
          />
        </label>
      )}
      <footer>
        <button type="button" className="quiet" onClick={() => close()}>
          {t('confirmCancel')}
        </button>
        <button
          type="button"
          className="primary"
          disabled={archive.disabled || !content || bytes > 2048 || unchanged}
          onClick={() =>
            void archive
              .writeEntry(content, replaces, { Kind: kind, ...(kind === 'Lesson' && named.length && { Tools: named }) })
              .then((written) => written && close(written))
          }
        >
          {t('save')}
        </button>
      </footer>
    </>
  );
}

/** Imports a text as a source. */
function Import({ t, archive, close }: Part & { close: () => void }) {
  const { sourceId, setSourceId, text, setText, disabled, importText, file } = archive;
  return (
    <>
      <label className="memory-file">
        <Icon name="import" />
        <span>{t('recallFile')}</span>
        <input
          type="file"
          accept="text/*,.md,.txt,.json"
          onChange={(event) => void file(event.target.files?.[0])}
          disabled={disabled}
        />
      </label>
      <label>
        {t('knowledgeName')}
        <input value={sourceId} onChange={(event) => setSourceId(event.target.value)} disabled={disabled} />
      </label>
      <label>
        {t('recallText')}
        <textarea value={text} rows={12} onChange={(event) => setText(event.target.value)} disabled={disabled} />
      </label>
      <footer>
        <button type="button" className="quiet" onClick={close}>
          {t('confirmCancel')}
        </button>
        <button
          type="button"
          className="primary"
          disabled={disabled || !sourceId || !text}
          onClick={() => void importText().then((done) => done && close())}
        >
          {t('sourceMemoryImport')}
        </button>
      </footer>
    </>
  );
}

/** Any registered memory operation, sent with a hand-written request. */
function AdvancedCall({ t, archive, client }: Part & { client: ArchiveProps['client'] }) {
  const { operation, setOperation, advanced, setAdvanced, disabled, advancedCall } = archive;
  return (
    <>
      <label>
        {t('sourceMemoryOperation')}
        <Select
          value={operation}
          onChange={(event) => setOperation(event.target.value as Operation)}
          disabled={disabled}
        >
          {MemoryOperations.filter(
            (row) => !row[0].startsWith('Federation/') || supports(client.api, 'SourceMemoryFederation'),
          ).map((row) => (
            <option key={row[0]}>{row[0]}</option>
          ))}
        </Select>
      </label>
      <CodeEditor value={advanced} onChange={setAdvanced} disabled={disabled} rows={8} t={t} />
      <footer>
        <button type="button" className="primary" disabled={disabled} onClick={() => void advancedCall()}>
          {t('sourceMemoryCall')}
        </button>
      </footer>
    </>
  );
}

function Archive({ choices, ...props }: ArchiveProps & { choices: ReactNode }) {
  const { client, access, t, report, submit, sessions, openSession } = props;
  const archive = useArchive(props);
  const { busy, pending, retry, receipt, mutate, disabled, sources, more, queryState, page } = archive;
  const part: Part = { t, report, archive };
  const [shelf, setShelf] = useState<Shelf>('Entries');
  const [filter, setFilter] = useState<EntryFilter>('All');
  const [opened, setOpened] = useState<MemorySourceRef>();
  const [dialog, setDialog] = useState<'import' | 'transfer' | 'advanced'>();
  const [entry, setEntry] = useState<{ initial: string; replaces?: MemorySourceRef; state?: MemoryEntryState }>();
  const close = () => setDialog(undefined);
  const adds = shelf === 'Entries' ? t('memoryEntryNew') : t('sourceMemoryImport');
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
  const searching = !!queryState || !!page;
  const listed = (sources?.items ?? []).filter(
    (version) =>
      version.State === 'Active' &&
      onShelf(shelf, version.Provenance.Kind) &&
      (shelf !== 'Entries' || entryShown(filter, version.Entry)),
  );
  const chosen = opened && sourceKey(opened);
  return (
    <>
      <header className="memory-head">
        <h1>{t('recallTitle')}</h1>
        {choices}
        <IndexStatus {...part} />
        <button
          type="button"
          className="icon-button"
          disabled={disabled}
          aria-label={adds}
          title={adds}
          onClick={() => (shelf === 'Entries' ? setEntry({ initial: '' }) : setDialog('import'))}
        >
          <Icon name="plus" />
        </button>
        <Menu
          icon="more"
          label={t('sourceMemoryMaintenance')}
          content={
            <>
              {supports(client.api, 'SourceMemoryFederation') && (
                <button onClick={() => setDialog('transfer')}>{t('sourceMemoryTransfer')}</button>
              )}
              <button onClick={() => setDialog('advanced')}>{t('sourceMemoryAdvanced')}</button>
            </>
          }
        />
      </header>
      {pending && (
        <aside className="banner wait" role="status">
          <p>{t('sourceMemoryPending')}</p>
          <button type="button" disabled={busy} onClick={() => void retry()}>
            {t('sourceMemoryRetry')}
          </button>
        </aside>
      )}
      <div className={opened ? 'memory-panes reading' : 'memory-panes'}>
        <section className="memory-index" aria-label={t('recallTitle')}>
          <SearchField {...part} left={() => setOpened(undefined)} />
          {!searching && (
            <div className="memory-shelves">
              <Segments
                label={t('recallTitle')}
                items={shelves.map((name) => [name, t(shelfNames[name])] as const)}
                value={shelf}
                choose={setShelf}
              />
              {shelf === 'Entries' && (
                <span className="entry-filters">
                  {(['Lesson', 'Review'] as const).map((name) => (
                    <button
                      key={name}
                      type="button"
                      className="icon-button"
                      aria-pressed={filter === name}
                      aria-label={t(entryFilterNames[name])}
                      title={t(entryFilterNames[name])}
                      onClick={() => setFilter(filter === name ? 'All' : name)}
                    >
                      <Icon name={name === 'Lesson' ? 'lesson' : 'review'} />
                    </button>
                  ))}
                </span>
              )}
            </div>
          )}
          <div className="memory-rows" key={searching ? 'search' : shelf}>
            {searching ? (
              <Hits part={part} chosen={chosen} open={setOpened} />
            ) : !sources ? (
              <Waiting t={t} />
            ) : (
              <>
                {listed.map((version) => (
                  <SourceRow
                    key={sourceKey(version.Source)}
                    part={part}
                    version={version}
                    chosen={chosen === sourceKey(version.Source)}
                    open={() => setOpened(version.Source)}
                  />
                ))}
                {sources.next && <Further again={sources.next} read={() => void more()} />}
                {!listed.length && !sources.next && <Vacant icon="memory" label={t('recallNone')} />}
              </>
            )}
          </div>
        </section>
        {opened ? (
          <Reader
            key={chosen}
            part={part}
            source={opened}
            sessions={sessions}
            openSession={openSession}
            back={() => setOpened(undefined)}
            removed={() => setOpened(undefined)}
            revise={(content) =>
              setEntry({
                initial: content,
                replaces: opened,
                state: sources?.items.find((item) => item.Source.SourceId === opened.SourceId)?.Entry,
              })
            }
          />
        ) : (
          <Nothing>{t('recallPick')}</Nothing>
        )}
      </div>
      <Modal
        open={!!entry}
        close={() => setEntry(undefined)}
        title={entry?.replaces ? t('memoryEntryEdit') : t('memoryEntryNew')}
        t={t}
      >
        {entry && (
          <EntryEditor
            {...part}
            initial={entry.initial}
            replaces={entry.replaces}
            state={entry.state}
            close={(written) => {
              setEntry(undefined);
              if (written) setOpened(written);
            }}
          />
        )}
      </Modal>
      <Modal open={dialog === 'import'} close={close} title={t('sourceMemoryImport')} t={t}>
        <Import {...part} close={close} />
      </Modal>
      <Modal open={dialog === 'transfer'} close={close} title={t('sourceMemoryTransfer')} t={t}>
        <Federation
          client={client}
          access={access}
          t={t}
          report={report}
          mutate={mutate}
          disabled={disabled}
          submit={submit}
        />
      </Modal>
      <Modal open={dialog === 'advanced'} close={close} title={t('sourceMemoryAdvanced')} t={t}>
        <AdvancedCall {...part} client={client} />
      </Modal>
    </>
  );
}
