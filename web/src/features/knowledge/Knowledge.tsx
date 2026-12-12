import { EditorActions } from '../../app/EditorActions.tsx';
import { useCallback, useEffect, useId, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { supports, type Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Select } from '../../app/Select.tsx';
import { toast } from '../../app/Toast.tsx';
import { ApiKey } from '../configuration/ApiKey.tsx';
import { Sidebar, type SidebarRow } from '../../app/Sidebar.tsx';
import { equal, object, type Data } from '../configuration/editor.ts';
import { fieldLabel } from '../configuration/Fields.tsx';
import { driverName, instanceName, instanceNameProblem } from '../configuration/instanceName.ts';
import { randomId } from '../../id.ts';
import { newParameters } from '../configuration/knowledge.ts';
import { inUseMessage } from '../configuration/deletion.ts';
import { TEST_GAP, testInstance } from '../gateway/client.ts';
import { InstanceStatus } from '../gateway/Gateway.tsx';
import {
  addressOf,
  addService,
  basesOf,
  collections,
  deleteBase,
  deleteService,
  folderOf,
  grantedTo,
  instanceOf,
  isFolder,
  loadKnowledge,
  noteIndexes,
  refOf,
  repositories,
  exactOf,
  saveBase,
  saveService,
  type Collection,
  type Knowledge as Loaded,
  type NoteIndex,
  type Repository,
} from './client.ts';
import { confirmAction } from '../../app/Confirm.tsx';

interface Props {
  api: Api;
  t: Translate;
  report: (error: unknown) => void;
}
type Selection = { service: string } | { base: string } | { newIn: string };

/** The name of a base, which recipes take as the name they bind it under. */
const BASE_NAME = /^[A-Za-z][A-Za-z0-9_-]{0,63}$/;
/** An example address of a service, by its driver. */
const addresses: Record<string, string> = {
  RAGFlow: 'http://127.0.0.1:9380',
  Elasticsearch: 'http://127.0.0.1:9200',
  MediaWiki: 'http://127.0.0.1/api.php',
  Confluence: 'https://example.atlassian.net/wiki',
  Notion: 'https://api.notion.com',
  GitLab: 'https://gitlab.example.com',
};
/** The driver whose services are folders of the Host. */
const FOLDERS = 'Markdown';
const FOLDER_EXAMPLE = '/home/user/notes';
/** The driver whose services have one address. */
const HOSTED = 'Notion';
/** The driver whose bases select projects of code. */
const GITLAB = 'GitLab';
/** The drivers whose notes the Host indexes itself. */
const INDEXED: readonly string[] = [FOLDERS, HOSTED, GITLAB];
/** What to give as the API key of a service. */
const keyNotes = {
  Elasticsearch: 'knowledgeElasticsearchKey',
  Confluence: 'knowledgeConfluenceKey',
  Notion: 'knowledgeNotionKey',
  GitLab: 'knowledgeGitLabKey',
} as const;
/** What a test of a service found. */
interface Found {
  collections: Collection[];
  indexes: NoteIndex[];
  repositories: Repository[];
}
/** The parameter that names the parts of a service a base searches, by the service's driver. */
const scopes: Record<string, string> = {
  RAGFlow: 'Datasets',
  MediaWiki: 'Namespaces',
  Confluence: 'Spaces',
  Markdown: 'Folders',
  Notion: 'Folders',
};
/** What those parts are called. */
const scopeNames = {
  RAGFlow: 'knowledgeDatasets',
  MediaWiki: 'knowledgeNamespaces',
  Confluence: 'knowledgeSpaces',
  Markdown: 'knowledgeFolders',
  Notion: 'knowledgePages',
} as const;
/** The namespace of a wiki's articles, which a base of a wiki searches unless told otherwise. */
const ARTICLES = 0;

/** The knowledge bases of the Host: the services they are on, and what each searches. */
export function Knowledge({ api, t, report, changed }: Props & { changed: () => Promise<void> }) {
  const [knowledge, setKnowledge] = useState<Loaded | null>(null),
    [chosen, setChosen] = useState<Selection | null>(null),
    [busy, setBusy] = useState(false),
    [adding, setAdding] = useState(false),
    [found, setFound] = useState<Record<string, Found>>({});
  const current = useRef(api);
  const load = useCallback(async () => {
    const value = await loadKnowledge(api);
    if (current.current === api) setKnowledge(value);
  }, [api]);
  useEffect(() => {
    current.current = api;
    setKnowledge(null);
    setFound({});
    void load().catch(report);
  }, [api, load]);
  /** Runs a change, then shows what the Host has. */
  async function change(act: () => Promise<unknown>, next?: Selection | null) {
    setBusy(true);
    try {
      await act();
      if (next !== undefined) setChosen(next);
      return true;
    } catch (error) {
      report(error);
      return false;
    } finally {
      try {
        await load();
        await changed();
      } catch (error) {
        report(error);
      }
      setBusy(false);
    }
  }
  const observe = useCallback(
    (service: string, result: unknown) =>
      setFound((value) => ({
        ...value,
        [service]: {
          collections: collections(result),
          indexes: noteIndexes(result),
          repositories: repositories(result),
        },
      })),
    [],
  );
  const writable = api.holds('Configuration:Write');
  const services = knowledge?.services ?? [];
  const base = chosen && 'base' in chosen ? knowledge?.bases.find((item) => item.Id === chosen.base) : undefined;
  const newIn = chosen && 'newIn' in chosen ? services.find((item) => item.Id === chosen.newIn) : undefined;
  // The first service shows until another choice is made.
  const service =
    base || newIn
      ? undefined
      : (services.find((item) => chosen && 'service' in chosen && item.Id === chosen.service) ?? services[0]);
  const host = base ? services.find((item) => item.Id === instanceOf(base)) : newIn;
  const rows: SidebarRow[] = services.map((item) => {
    const id = String(item.Id);
    return {
      key: id,
      ...instanceName(item),
      ...(writable && {
        add: { label: t('knowledgeBaseAdd'), disabled: busy, select: () => setChosen({ newIn: id }) },
      }),
      items: [
        {
          key: `${id}\u0000service`,
          label: t('knowledgeServiceSettings'),
          current: service?.Id === id,
          select: () => setChosen({ service: id }),
        },
        ...basesOf(knowledge!, id).map((own) => ({
          key: `${id}\u0000base\u0000${String(own.Id)}`,
          label: String(own.Id),
          current: base?.Id === own.Id,
          select: () => setChosen({ base: String(own.Id) }),
        })),
        ...(newIn?.Id === id
          ? [{ key: `${id}\u0000new`, label: t('knowledgeBaseNew'), current: true, select: () => {} }]
          : []),
      ],
    };
  });
  return (
    <main className="configuration knowledge">
      <Sidebar
        t={t}
        title={t('knowledgeTitle')}
        {...(writable && {
          add: { label: t('knowledgeServiceAdd'), disabled: !knowledge || busy, select: () => setAdding(true) },
        })}
        rows={rows}
      />
      {!knowledge ? (
        <section className="config-editor" aria-busy="true" />
      ) : host && (base || newIn) ? (
        <BaseEditor
          key={base ? `${String(base.Id)}@${String(base.Revision)}` : `new:${String(host.Id)}`}
          api={api}
          t={t}
          report={report}
          knowledge={knowledge}
          service={host}
          base={base}
          busy={busy}
          found={found[String(host.Id)]}
          observe={observe}
          change={change}
        />
      ) : service ? (
        <ServiceEditor
          key={`${String(service.Id)}@${String(service.Revision)}`}
          api={api}
          t={t}
          report={report}
          knowledge={knowledge}
          service={service}
          busy={busy}
          found={found[String(service.Id)]}
          observe={observe}
          change={change}
        />
      ) : (
        <section className="config-editor">
          <p className="muted">{t('knowledgeEmpty')}</p>
        </section>
      )}
      {knowledge && adding && (
        <NewService
          t={t}
          knowledge={knowledge}
          busy={busy}
          close={() => setAdding(false)}
          add={async (value) => {
            if (await change(() => addService(api, knowledge, value), { service: value.id })) setAdding(false);
          }}
        />
      )}
    </main>
  );
}

function NewService({
  t,
  knowledge,
  busy,
  close,
  add,
}: {
  t: Translate;
  knowledge: Loaded;
  busy: boolean;
  close: () => void;
  add: (service: { id: string; displayName: string; driver: string; endpoint: string }) => Promise<void>;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [driver, setDriver] = useState(knowledge.drivers[0]?.Id ?? ''),
    [label, setLabel] = useState(''),
    [endpoint, setEndpoint] = useState('');
  useEffect(() => dialog.current?.showModal(), []);
  const folder = driver === FOLDERS;
  const valid = folder ? isFolder(endpoint) : URL.canParse(endpoint);
  const problem = instanceNameProblem(label, driver, knowledge.instances);
  return (
    <dialog ref={dialog} className="branch-dialog knowledge-dialog" onClose={close}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (!problem && valid)
            void add({
              id: randomId(),
              displayName: label,
              driver,
              endpoint: folder ? addressOf(endpoint.replace(/\/+$/, '')) : endpoint,
            });
        }}
      >
        <h3>{t('knowledgeServiceAdd')}</h3>
        <label>
          {t('knowledgeServiceType')}
          <Select
            value={driver}
            onChange={(event) => {
              setDriver(event.target.value);
              setEndpoint(event.target.value === HOSTED ? addresses[HOSTED]! : '');
            }}
          >
            {knowledge.drivers.map((item) => (
              <option key={item.Id} value={item.Id}>
                {driverName(item.Id)}
              </option>
            ))}
          </Select>
        </label>
        <label>
          {t('instanceLabel')}
          <input
            value={label}
            autoFocus
            placeholder="Local"
            maxLength={64}
            aria-invalid={!!label && !!problem}
            onChange={(event) => setLabel(event.target.value)}
          />
        </label>
        {label && problem && (
          <p className="muted">
            {problem === 'instanceTaken'
              ? t(problem, { Name: label, Driver: driverName(driver) })
              : t('instanceLabelInvalid')}
          </p>
        )}
        <label>
          {t(folder ? 'knowledgeFolder' : 'fieldEndpoint')}
          <input
            value={endpoint}
            type={folder ? 'text' : 'url'}
            placeholder={folder ? FOLDER_EXAMPLE : addresses[driver]}
            onChange={(event) => setEndpoint(event.target.value.trim())}
          />
        </label>
        <div className="actions">
          <button type="button" className="quiet" onClick={close}>
            {t('apiKeyCancel')}
          </button>
          <button className="primary" disabled={busy || !!problem || !valid}>
            {t('knowledgeServiceAdd')}
          </button>
        </div>
      </form>
    </dialog>
  );
}

interface EditorProps extends Props {
  knowledge: Loaded;
  service: Data;
  busy: boolean;
  observe: (service: string, result: unknown) => void;
  change: (act: () => Promise<unknown>, next?: Selection | null) => Promise<boolean>;
}

function ServiceEditor({
  api,
  t,
  report,
  knowledge,
  service,
  busy,
  found,
  observe,
  change,
}: EditorProps & { found: Found | undefined }) {
  const [draft, setDraft] = useState<Data>(service);
  const { label, badge } = instanceName(service);
  const id = String(service.Id);
  const bases = basesOf(knowledge, id);
  const writable = api.holds('Configuration:Write');
  const driver = String(service.Driver);
  const folder = driver === FOLDERS;
  const valid = folder ? isFolder(folderOf(String(draft.Endpoint))) : URL.canParse(String(draft.Endpoint));
  const set = (key: string, value: string) =>
    setDraft((was) => {
      const next = { ...was, [key]: value };
      if (!value && key === 'DisplayName') delete next.DisplayName;
      return next;
    });
  const save = async (body: Data) => {
    if (await change(() => saveService(api, knowledge, body), { service: id })) toast(t('configPublished'));
  };
  return (
    <section className="config-editor">
      <header className="editor-head">
        <div className="editor-title">
          <h2>{label}</h2>
          {badge && <span className="tag">{badge}</span>}
        </div>
        {writable && (
          <EditorActions
            t={t}
            items={[
              !bases.length &&
                supports(api, 'ConfigDeletion') && {
                  label: t('configDelete'),
                  icon: 'trash',
                  danger: true,
                  disabled: busy,
                  select: async () => {
                    if (!(await confirmAction(t('knowledgeServiceDeleteConfirm', { Name: label }), t('configDelete'))))
                      return;
                    void change(
                      () =>
                        deleteService(api, service).catch((error: unknown) => {
                          const refused = inUseMessage(t, error, label);
                          if (!refused) throw error;
                          toast(refused, 'bad');
                        }),
                      null,
                    );
                  },
                },
            ]}
            save={{ disabled: busy || !valid || equal(draft, service), select: () => void save(draft) }}
          />
        )}
      </header>
      <InstanceStatus
        api={api}
        t={t}
        report={report}
        instance={exactOf(service)}
        observed={(result) => observe(id, result)}
        tiles={
          !folder && (
            <ApiKey
              api={api}
              t={t}
              report={report}
              instance={id}
              secretRef={typeof service.SecretRef === 'string' ? service.SecretRef : undefined}
              use={(secretRef) => void save({ ...draft, SecretRef: secretRef })}
              tile
            />
          )
        }
      />
      <div className="knowledge-fields">
        <TextField
          label={t('knowledgeName')}
          value={String(draft.DisplayName ?? '')}
          placeholder={label}
          max={64}
          change={(value) => set('DisplayName', value)}
        />
        <TextField
          label={t(folder ? 'knowledgeFolder' : 'fieldEndpoint')}
          value={folder ? folderOf(String(draft.Endpoint)) : String(draft.Endpoint ?? '')}
          placeholder={folder ? FOLDER_EXAMPLE : addresses[driver]}
          invalid={!valid}
          change={(value) => set('endpoint', folder ? addressOf(value) : value.trim())}
        />
      </div>
      {driver in keyNotes && <p className="muted">{t(keyNotes[driver as keyof typeof keyNotes])}</p>}
      {driver === GITLAB && !!found?.repositories.length && (
        <section className="overview-block">
          <h3>{t('knowledgeRepositories')}</h3>
          <ul className="knowledge-repositories">
            {found.repositories.map((repository) => (
              <li key={repository.folder}>
                <span>{repository.folder}</span>
                <small className="muted">
                  {t('knowledgeRepository', {
                    Commit: repository.commit.slice(0, 8) || '—',
                    Files: String(repository.files),
                    Skipped: String(repository.skipped),
                  })}
                </small>
              </li>
            ))}
          </ul>
        </section>
      )}
    </section>
  );
}

function BaseEditor({
  api,
  t,
  report,
  knowledge,
  service,
  base,
  busy,
  found,
  observe,
  change,
}: EditorProps & { base: Data | undefined; found: Found | undefined }) {
  const driver = String(service.Driver);
  const serviceId = String(service.Id);
  const notes = INDEXED.includes(driver);
  const saved = object(base?.Parameters) ? base.Parameters : startingParameters(driver, knowledge);
  const [name, setName] = useState(base ? String(base.Id) : ''),
    [draft, setDraft] = useState<Data>(saved),
    [filter, setFilter] = useState<string | null>(null),
    [failed, setFailed] = useState(false);
  const writable = api.holds('Configuration:Write');
  const scope = scopes[driver];
  const code = driver === GITLAB;
  async function read() {
    setFailed(false);
    const instance = exactOf(service);
    try {
      observe(serviceId, await testInstance(api, instance));
    } catch (error) {
      setFailed(true);
      report(error);
    }
  }
  const index = base && found?.indexes.find((item) => item.base === base.Id);
  const building = notes && !!base && !!found && !failed && (!index || index.waiting > 0 || index.notes === undefined);
  useEffect(() => {
    if ((scope || code) && writable && (!found || (notes && base))) void read();
  }, []);
  // An index being built is looked at again until it is whole.
  useEffect(() => {
    if (!building || !writable) return;
    const timer = setTimeout(() => void read(), TEST_GAP);
    return () => clearTimeout(timer);
  }, [building, found]);
  const set = (key: string, value: unknown) =>
    setDraft((was) => {
      const next = { ...was, [key]: value };
      if (value === undefined) delete next[key];
      return next;
    });
  // The filter is JSON, read when the base is saved.
  let filterValue = draft.Filter;
  let filterValid = true;
  if (filter !== null)
    try {
      filterValue = filter.trim() ? (JSON.parse(filter) as unknown) : undefined;
      filterValid = filterValue === undefined || object(filterValue);
    } catch {
      filterValid = false;
    }
  const parameters = { ...draft, Filter: filterValue };
  if (filterValue === undefined) delete (parameters as Data).Filter;
  const nameProblem = base
    ? undefined
    : !BASE_NAME.test(name)
      ? t('knowledgeNameInvalid')
      : knowledge.bindingIds.has(name)
        ? t('knowledgeNameTaken', { Name: name })
        : undefined;
  const listOf = (key: string) => (Array.isArray(draft[key]) ? (draft[key] as unknown[]) : []);
  const complete =
    !nameProblem &&
    filterValid &&
    (driver !== 'RAGFlow' || listOf('Datasets').length > 0) &&
    (!code || listOf('Projects').length + listOf('Groups').length > 0) &&
    (!notes || draft.Folders === undefined || listOf('Folders').length > 0) &&
    (driver !== 'Elasticsearch' || (!!draft.Index && listOf('TextFields').length > 0));
  const same = !!base && equal(parameters, saved);
  const label = (key: string) => fieldLabel(key, t, 'CapabilityBindings');
  const text = (key: string, placeholder?: string) => (
    <TextField
      label={label(key)}
      value={String(draft[key] ?? '')}
      placeholder={placeholder}
      change={(value) => set(key, value || undefined)}
    />
  );
  const number = (key: string, min: number, max: number, whole: boolean, placeholder: string) => (
    <NumberField
      label={label(key)}
      value={typeof draft[key] === 'number' ? draft[key] : undefined}
      min={min}
      max={max}
      whole={whole}
      placeholder={placeholder}
      change={(value) => set(key, value)}
    />
  );
  const model = (key: string, bindings: Data[]) => {
    const chosen = object(draft[key]) ? String(draft[key].Id) : '';
    return (
      <div className="config-field">
        <label>
          {label(key)}
          <Select
            value={chosen}
            onChange={(event) => {
              const binding = bindings.find((item) => item.Id === event.target.value);
              set(key, binding && refOf(binding));
            }}
          >
            <option value="">{t('knowledgeModelNone')}</option>
            {chosen && !bindings.some((item) => item.Id === chosen) && <option value={chosen}>{chosen}</option>}
            {bindings.map((item) => (
              <option key={String(item.Id)} value={String(item.Id)}>
                {String(item.Id)}
              </option>
            ))}
          </Select>
        </label>
      </div>
    );
  };
  const items = found?.collections ?? [];
  // A base of notes that names no folders searches all of them.
  const chosenScope = scope ? listOf(scope) : [];
  const all = notes && draft.Folders === undefined;
  const id = useId();
  return (
    <section className="config-editor">
      <header className="editor-head">
        <div className="editor-title">
          <h2>{base ? name : t('knowledgeBaseNew')}</h2>
          <span className="tag">{driverName(driver)}</span>
        </div>
        {writable && (
          <EditorActions
            t={t}
            items={[
              base &&
                supports(api, 'ConfigDeletion') && {
                  label: t('configDelete'),
                  icon: 'trash',
                  danger: true,
                  disabled: busy,
                  select: async () => {
                    if (
                      await confirmAction(
                        t('knowledgeBaseDeleteConfirm', {
                          Name: name,
                          Count: grantedTo(knowledge, String(base.Id)).size,
                        }),
                        t('configDelete'),
                      )
                    )
                      void change(() => deleteBase(api, knowledge, base), { service: serviceId });
                  },
                },
            ]}
            save={{
              disabled: busy || !complete || same,
              select: async () => {
                const saving = { id: name, service: serviceId, parameters };
                if (await change(() => saveBase(api, knowledge, saving), { base: name })) toast(t('configPublished'));
              },
            }}
          />
        )}
      </header>
      <div className="knowledge-fields">
        {!base && (
          <TextField
            label={t('knowledgeName')}
            value={name}
            placeholder="Notes"
            invalid={!!name && !!nameProblem}
            note={name ? nameProblem : undefined}
            change={(value) => setName(value.trim())}
          />
        )}
        <TextField
          wide
          label={t('knowledgeDescription')}
          note={t('knowledgeDescriptionNote')}
          value={String(draft.Description ?? '')}
          max={1024}
          change={(value) => set('description', value.trim() ? value : undefined)}
        />
      </div>
      {notes && base && found && (
        <p className={index?.error ? 'knowledge-index bad' : 'knowledge-index muted'}>
          {index?.error
            ? index.error === 'Notes.Unreadable'
              ? t('notesUnreadable')
              : t('knowledgeIndexFailed', { Code: index.error })
            : index && !building
              ? t('knowledgeIndexed', { Notes: String(index.notes), Passages: String(index.passages) })
              : index?.passages
                ? t('knowledgeIndexing', {
                    Done: String(index.passages - index.waiting),
                    Total: String(index.passages),
                  })
                : t('knowledgeIndexStarting')}
        </p>
      )}
      {scope && !(notes && found && !items.length) && (
        <Choices
          t={t}
          title={t(scopeNames[driver as keyof typeof scopeNames])}
          busy={!found && !failed}
          failed={failed}
          retry={() => void read()}
          choices={items.map((item) => ({
            value: item.id,
            label: item.name || (driver === 'MediaWiki' ? t('knowledgeArticles') : String(item.id)),
            ...(item.documents !== undefined ? { count: item.documents } : {}),
          }))}
          chosen={
            (all
              ? items.map((item) => item.id)
              : chosenScope.length || driver !== 'MediaWiki'
                ? chosenScope
                : [ARTICLES]) as (string | number)[]
          }
          change={(value) =>
            set(
              scope,
              notes
                ? items.length === value.length && items.every((item) => value.includes(item.id))
                  ? undefined
                  : value
                : value.length || driver === 'RAGFlow'
                  ? value
                  : undefined,
            )
          }
        />
      )}
      {code && (
        <>
          {(['Projects', 'Groups'] as const).map((key) => (
            <Choices
              key={key}
              t={t}
              title={t(key === 'Projects' ? 'knowledgeProjects' : 'knowledgeGroups')}
              busy={!found && !failed}
              failed={failed}
              retry={() => void read()}
              choices={items
                .filter((item) => (item.kind === 'Group') === (key === 'Groups'))
                .map((item) => ({ value: item.id, label: item.name || String(item.id) }))}
              chosen={listOf(key) as string[]}
              change={(value) => set(key, value.length ? value : undefined)}
            />
          ))}
          <Choices
            t={t}
            title={t('knowledgeAlso')}
            busy={false}
            failed={false}
            retry={() => {}}
            choices={[
              { value: 'Wiki', label: t('knowledgeWiki') },
              { value: 'Snippets', label: t('knowledgeSnippets') },
            ]}
            chosen={(['Wiki', 'Snippets'] as const).filter((key) => draft[key] === true)}
            change={(value) => {
              set('Wiki', value.includes('Wiki') || undefined);
              set('Snippets', value.includes('Snippets') || undefined);
            }}
          />
          <div className="knowledge-fields">
            <TextField
              wide
              split
              label={t('knowledgePaths')}
              note={t('knowledgePathsNote')}
              value={listOf('Folders').join(', ')}
              placeholder="Group/Project/src"
              change={(value) => {
                const paths = value
                  .split(/[,，\s]+/)
                  .map((item) => item.trim().replace(/^\/+|\/+$/g, ''))
                  .filter(Boolean);
                set('Folders', paths.length ? paths : undefined);
              }}
            />
          </div>
        </>
      )}
      {driver === 'Elasticsearch' && (
        <div className="knowledge-fields">
          {text('Index', 'articles')}
          <TextField
            label={label('TextFields')}
            value={listOf('TextFields').join(', ')}
            placeholder="title^2, body"
            split
            change={(value) =>
              set(
                'TextFields',
                value
                  .split(/[,，\s]+/)
                  .map((item) => item.trim())
                  .filter(Boolean),
              )
            }
          />
          {text('TitleField', 'title')}
          {text('UrlField', 'url')}
          {text('LocationField', 'section')}
        </div>
      )}
      <section className="overview-block">
        <h3>{t('knowledgeSettings')}</h3>
        <div className="knowledge-fields">
          {number('Limit', 1, 50, true, '5')}
          {notes && (
            <>
              {model('Embedding', knowledge.embeddings)}
              {model('Rerank', knowledge.rerankers)}
            </>
          )}
          {driver === 'RAGFlow' && (
            <>
              {number('SimilarityThreshold', 0, 1, false, '0.2')}
              {number('VectorWeight', 0, 1, false, '0.3')}
              {number('Candidates', 1, 1024, true, '1024')}
              {text('RerankModel')}
            </>
          )}
        </div>
        {driver === 'Elasticsearch' && (
          <div className="config-field">
            <label htmlFor={id}>{label('Filter')}</label>
            <textarea
              id={id}
              rows={3}
              spellCheck={false}
              placeholder='{"term": {"status": "published"}}'
              value={filter ?? (draft.Filter === undefined ? '' : JSON.stringify(draft.Filter, null, 2))}
              aria-invalid={!filterValid}
              onChange={(event) => setFilter(event.target.value)}
            />
          </div>
        )}
      </section>
    </section>
  );
}

/** The parameters a new base starts with; one of notes takes the models the Host has for them. */
function startingParameters(driver: string, knowledge: Loaded): Data {
  const parameters = newParameters(driver);
  if (!INDEXED.includes(driver)) return parameters;
  const [embedding] = knowledge.embeddings,
    [reranker] = knowledge.rerankers;
  return {
    ...parameters,
    Limit: 8,
    ...(embedding && { Embedding: refOf(embedding) }),
    ...(reranker && { Rerank: refOf(reranker) }),
  };
}

/** A set of names, each switched on or off. */
function Choices({
  t,
  title,
  busy,
  failed,
  retry,
  choices,
  chosen,
  change,
}: {
  t: Translate;
  title: string;
  busy: boolean;
  failed: boolean;
  retry: () => void;
  choices: { value: string | number; label: string; count?: number }[];
  chosen: (string | number)[];
  change: (value: (string | number)[]) => void;
}) {
  const missing = busy || failed ? [] : chosen.filter((value) => !choices.some((choice) => choice.value === value));
  const all = choices.length > 0 && choices.every((choice) => chosen.includes(choice.value));
  return (
    <section className="overview-block">
      <h3 className="knowledge-choices-head">
        {title}
        {choices.length > 1 && (
          <button type="button" className="quiet" onClick={() => change(all ? [] : choices.map((item) => item.value))}>
            {t(all ? 'knowledgeSelectNone' : 'knowledgeSelectAll')}
          </button>
        )}
        {failed && (
          <button type="button" className="quiet" onClick={retry}>
            {t('refresh')}
          </button>
        )}
      </h3>
      {busy ? (
        <p className="muted late">{t('loading')}</p>
      ) : failed ? (
        <p className="muted">{t('knowledgeListFailed')}</p>
      ) : (
        <div className="chip-choices">
          {choices.map((choice) => {
            const on = chosen.includes(choice.value);
            return (
              <button
                type="button"
                key={choice.value}
                className="chip-choice"
                aria-pressed={on}
                onClick={() =>
                  change(on ? chosen.filter((value) => value !== choice.value) : [...chosen, choice.value])
                }
              >
                {choice.label}
                {choice.count !== undefined && <small>{choice.count}</small>}
              </button>
            );
          })}
          {missing.map((value) => (
            <button
              type="button"
              key={value}
              className="chip-choice"
              aria-pressed
              onClick={() => change(chosen.filter((item) => item !== value))}
            >
              {value}
              <small>{t('knowledgeMissing')}</small>
            </button>
          ))}
        </div>
      )}
    </section>
  );
}

function TextField({
  label,
  value,
  placeholder,
  note,
  invalid = false,
  wide = false,
  split = false,
  max,
  change,
}: {
  label: string;
  value: string;
  placeholder?: string;
  note?: ReactNode;
  invalid?: boolean;
  wide?: boolean;
  /** The value is a list joined for display, so what is typed stays as it is until the field is left. */
  split?: boolean;
  max?: number;
  change: (value: string) => void;
}) {
  const id = useId();
  const [typed, setTyped] = useState<string | null>(null);
  return (
    <div className={wide ? 'config-field wide' : 'config-field'}>
      <label htmlFor={id}>{label}</label>
      <input
        id={id}
        value={split ? (typed ?? value) : value}
        placeholder={placeholder}
        maxLength={max}
        aria-invalid={invalid || undefined}
        onBlur={() => setTyped(null)}
        onChange={(event) => {
          if (split) setTyped(event.target.value);
          change(event.target.value);
        }}
      />
      {note && <small>{note}</small>}
    </div>
  );
}

function NumberField({
  label,
  value,
  min,
  max,
  whole,
  placeholder,
  change,
}: {
  label: string;
  value: number | undefined;
  min: number;
  max: number;
  whole: boolean;
  placeholder: string;
  change: (value: number | undefined) => void;
}) {
  const id = useId();
  const [typed, setTyped] = useState<string | null>(null);
  const valid = (text: string) => {
    const number = Number(text);
    return text !== '' && number >= min && number <= max && (!whole || Number.isSafeInteger(number));
  };
  return (
    <div className="config-field">
      <label htmlFor={id}>{label}</label>
      <input
        id={id}
        inputMode={whole ? 'numeric' : 'decimal'}
        value={typed ?? (value === undefined ? '' : String(value))}
        placeholder={placeholder}
        aria-invalid={(typed !== null && typed !== '' && !valid(typed)) || undefined}
        onBlur={() => setTyped(null)}
        onChange={(event) => {
          const text = event.target.value.trim();
          setTyped(text);
          if (text === '') change(undefined);
          else if (valid(text)) change(Number(text));
        }}
      />
    </div>
  );
}
