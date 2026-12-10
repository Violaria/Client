import { useCallback, useEffect, useId, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { supports, type Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Failure } from '../../protocol.ts';
import { Select } from '../../app/Select.tsx';
import { toast } from '../../app/Toast.tsx';
import { ApiKey } from '../configuration/ApiKey.tsx';
import { AddButton, VersionIndex, type IndexRow } from '../configuration/VersionIndex.tsx';
import { equal, object, type Data } from '../configuration/editor.ts';
import { memberName, members } from '../configuration/family.ts';
import { fieldLabel } from '../configuration/Fields.tsx';
import { instanceName } from '../configuration/instanceName.ts';
import { newParameters } from '../configuration/knowledge.ts';
import { inUseMessage } from '../configuration/deletion.ts';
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
  probe,
  refOf,
  saveBase,
  saveService,
  type Collection,
  type Knowledge as Loaded,
  type NoteIndex,
} from './client.ts';

interface Props {
  api: Api;
  t: Translate;
  report: (error: unknown) => void;
}
type Selection = { service: string } | { base: string } | { newIn: string };

/** The label of a new service: the part of an instance ID after its driver. */
const SERVICE_LABEL = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/;
/** The name of a base, which recipes take as the name they bind it under. */
const BASE_NAME = /^[A-Za-z][A-Za-z0-9_-]{0,63}$/;
/** An example address of a service, by its driver. */
const addresses: Record<string, string> = {
  RAGFlow: 'http://127.0.0.1:9380',
  Elasticsearch: 'http://127.0.0.1:9200',
  MediaWiki: 'http://127.0.0.1/api.php',
};
/** The driver whose services are folders of the Host. */
const FOLDERS = 'Markdown';
const FOLDER_EXAMPLE = '/srv/knowledge';
/** What a test of a service found. */
interface Found {
  collections: Collection[];
  indexes: NoteIndex[];
}
/** The parameter that names the parts of a service a base searches, by the service's driver. */
const scopes: Record<string, string> = {
  RAGFlow: 'datasets',
  MediaWiki: 'namespaces',
  Markdown: 'folders',
};
/** The namespace of a wiki's articles, which a base of a wiki searches unless told otherwise. */
const ARTICLES = 0;
/** The Host tests a service at most this often, in milliseconds. */
const PROBE_GAP = 10_500;

/** The knowledge bases of the Host: the services they are on, what each searches, and the recipes that may. */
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
        [service]: { collections: collections(result), indexes: noteIndexes(result) },
      })),
    [],
  );
  const writable = api.holds('configuration:write');
  const services = knowledge?.services ?? [];
  const base = chosen && 'base' in chosen ? knowledge?.bases.find((item) => item.id === chosen.base) : undefined;
  const newIn = chosen && 'newIn' in chosen ? services.find((item) => item.id === chosen.newIn) : undefined;
  // The first service shows until another choice is made.
  const service =
    base || newIn
      ? undefined
      : (services.find((item) => chosen && 'service' in chosen && item.id === chosen.service) ?? services[0]);
  const host = base ? services.find((item) => item.id === instanceOf(base)) : newIn;
  const rows: IndexRow[] = services.flatMap((item) => {
    const id = String(item.id);
    return [
      {
        key: id,
        ...instanceName(item),
        current: service?.id === id,
        select: () => setChosen({ service: id }),
      },
      ...basesOf(knowledge!, id).map((own) => ({
        key: `${id}\u0000${String(own.id)}`,
        label: String(own.id),
        depth: 1 as const,
        current: base?.id === own.id,
        select: () => setChosen({ base: String(own.id) }),
      })),
      ...(writable
        ? [
            {
              key: `${id}\u0000new`,
              label: `+ ${t('knowledgeBaseAdd')}`,
              depth: 1 as const,
              action: true,
              current: newIn?.id === id,
              select: () => setChosen({ newIn: id }),
            },
          ]
        : []),
    ];
  });
  return (
    <main className="configuration knowledge">
      <aside className="config-navigation">
        <div className="config-nav-head">
          <h1>{t('knowledgeTitle')}</h1>
          {writable && (
            <AddButton label={t('knowledgeServiceAdd')} disabled={!knowledge || busy} onClick={() => setAdding(true)} />
          )}
        </div>
        <VersionIndex t={t} rows={rows} />
      </aside>
      {!knowledge ? (
        <section className="config-editor" aria-busy="true" />
      ) : host && (base || newIn) ? (
        <BaseEditor
          key={base ? `${String(base.id)}@${String(base.revision)}` : `new:${String(host.id)}`}
          api={api}
          t={t}
          report={report}
          knowledge={knowledge}
          service={host}
          base={base}
          busy={busy}
          found={found[String(host.id)]}
          observe={observe}
          change={change}
        />
      ) : service ? (
        <ServiceEditor
          key={`${String(service.id)}@${String(service.revision)}`}
          api={api}
          t={t}
          report={report}
          knowledge={knowledge}
          service={service}
          busy={busy}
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
  add: (service: { id: string; driver: string; endpoint: string }) => Promise<void>;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [driver, setDriver] = useState(knowledge.drivers[0]?.id ?? ''),
    [label, setLabel] = useState(''),
    [endpoint, setEndpoint] = useState('');
  useEffect(() => dialog.current?.showModal(), []);
  const id = `${driver}@${label}`;
  const folder = driver === FOLDERS;
  const valid = folder ? isFolder(endpoint) : URL.canParse(endpoint);
  const problem = !SERVICE_LABEL.test(label)
    ? 'instanceLabelInvalid'
    : knowledge.instanceIds.has(id)
      ? 'instanceTaken'
      : undefined;
  return (
    <dialog ref={dialog} className="branch-dialog knowledge-dialog" onClose={close}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (!problem && valid)
            void add({ id, driver, endpoint: folder ? addressOf(endpoint.replace(/\/+$/, '')) : endpoint });
        }}
      >
        <h3>{t('knowledgeServiceAdd')}</h3>
        <label>
          {t('knowledgeServiceType')}
          <Select value={driver} onChange={(event) => setDriver(event.target.value)}>
            {knowledge.drivers.map((item) => (
              <option key={item.id} value={item.id}>
                {item.id === FOLDERS ? t('knowledgeMarkdown') : item.id}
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
            aria-invalid={!!label && !!problem}
            onChange={(event) => setLabel(event.target.value.trim())}
          />
        </label>
        {label && problem && (
          <p className="muted">{problem === 'instanceTaken' ? t(problem, { id }) : t('instanceLabelInvalid')}</p>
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

function ServiceEditor({ api, t, report, knowledge, service, busy, observe, change }: EditorProps) {
  const [draft, setDraft] = useState<Data>(service);
  const { label, badge } = instanceName(service);
  const id = String(service.id);
  const bases = basesOf(knowledge, id);
  const writable = api.holds('configuration:write');
  const driver = String(service.driver);
  const folder = driver === FOLDERS;
  const valid = folder ? isFolder(folderOf(String(draft.endpoint))) : URL.canParse(String(draft.endpoint));
  const set = (key: string, value: string) =>
    setDraft((was) => {
      const next = { ...was, [key]: value };
      if (!value && key === 'displayName') delete next.displayName;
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
          <div className="editor-actions">
            {!bases.length && supports(api, 'configDeletion') && (
              <button
                type="button"
                className="danger"
                disabled={busy}
                onClick={() => {
                  if (!confirm(t('knowledgeServiceDeleteConfirm', { name: label }))) return;
                  void change(
                    () =>
                      deleteService(api, service).catch((error: unknown) => {
                        const refused = inUseMessage(t, error, id);
                        if (!refused) throw error;
                        toast(refused, 'bad');
                      }),
                    null,
                  );
                }}
              >
                {t('configDelete')}
              </button>
            )}
            <button
              type="button"
              className="primary"
              disabled={busy || !valid || equal(draft, service)}
              onClick={() => void save(draft)}
            >
              {t('save')}
            </button>
          </div>
        )}
      </header>
      <InstanceStatus
        api={api}
        t={t}
        report={report}
        instance={refOf(service)}
        observed={(result) => observe(id, result)}
        tiles={
          !folder && (
            <ApiKey
              api={api}
              t={t}
              report={report}
              instance={id}
              secretRef={typeof service.secretRef === 'string' ? service.secretRef : undefined}
              use={(secretRef) => void save({ ...draft, secretRef })}
              tile
            />
          )
        }
      />
      <div className="knowledge-fields">
        <TextField
          label={t('knowledgeName')}
          value={String(draft.displayName ?? '')}
          placeholder={label}
          max={64}
          change={(value) => set('displayName', value)}
        />
        <TextField
          label={t(folder ? 'knowledgeFolder' : 'fieldEndpoint')}
          value={folder ? folderOf(String(draft.endpoint)) : String(draft.endpoint ?? '')}
          placeholder={folder ? FOLDER_EXAMPLE : addresses[driver]}
          invalid={!valid}
          change={(value) => set('endpoint', folder ? addressOf(value) : value.trim())}
        />
      </div>
      {driver === 'Elasticsearch' && <p className="muted">{t('knowledgeElasticsearchKey')}</p>}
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
  const driver = String(service.driver);
  const serviceId = String(service.id);
  const notes = driver === FOLDERS;
  const saved = object(base?.parameters) ? base.parameters : startingParameters(driver, knowledge);
  const granted = base ? grantedTo(knowledge, String(base.id)) : new Set<string>();
  const [name, setName] = useState(base ? String(base.id) : ''),
    [draft, setDraft] = useState<Data>(saved),
    [recipes, setRecipes] = useState<ReadonlySet<string>>(granted),
    [filter, setFilter] = useState<string | null>(null),
    [failed, setFailed] = useState(false);
  const writable = api.holds('configuration:write');
  const scope = scopes[driver];
  async function read() {
    setFailed(false);
    const instance = refOf(service);
    for (let attempt = 0; ; attempt++)
      try {
        return observe(serviceId, await probe(api, instance));
      } catch (error) {
        // The Host spaces its tests; one that came too soon is made again.
        if (attempt < 2 && error instanceof Failure && error.code === 'gateway.probeInterval')
          await new Promise((resolve) => setTimeout(resolve, PROBE_GAP));
        else {
          setFailed(true);
          return report(error);
        }
      }
  }
  const index = base && found?.indexes.find((item) => item.base === base.id);
  const building = notes && !!base && !!found && !failed && (!index || index.waiting > 0 || index.notes === undefined);
  useEffect(() => {
    if (scope && writable && (!found || (notes && base))) void read();
  }, []);
  // An index being built is looked at again until it is whole.
  useEffect(() => {
    if (!building || !writable) return;
    const timer = setTimeout(() => void read(), PROBE_GAP);
    return () => clearTimeout(timer);
  }, [building, found]);
  const set = (key: string, value: unknown) =>
    setDraft((was) => {
      const next = { ...was, [key]: value };
      if (value === undefined) delete next[key];
      return next;
    });
  // The filter is JSON, read when the base is saved.
  let filterValue = draft.filter;
  let filterValid = true;
  if (filter !== null)
    try {
      filterValue = filter.trim() ? (JSON.parse(filter) as unknown) : undefined;
      filterValid = filterValue === undefined || object(filterValue);
    } catch {
      filterValid = false;
    }
  const parameters = { ...draft, filter: filterValue };
  if (filterValue === undefined) delete (parameters as Data).filter;
  const nameProblem = base
    ? undefined
    : !BASE_NAME.test(name)
      ? t('knowledgeNameInvalid')
      : knowledge.bindingIds.has(name)
        ? t('knowledgeNameTaken', { name })
        : undefined;
  const listOf = (key: string) => (Array.isArray(draft[key]) ? (draft[key] as unknown[]) : []);
  const complete =
    !nameProblem &&
    filterValid &&
    (driver !== 'RAGFlow' || listOf('datasets').length > 0) &&
    (!notes || draft.folders === undefined || listOf('folders').length > 0) &&
    (driver !== 'Elasticsearch' || (!!draft.index && listOf('textFields').length > 0));
  const same = !!base && equal(parameters, saved) && equal([...recipes].sort(), [...granted].sort());
  const label = (key: string) => fieldLabel(key, t, 'capabilityBindings');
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
    const chosen = object(draft[key]) ? String(draft[key].id) : '';
    return (
      <div className="config-field">
        <label>
          {label(key)}
          <Select
            value={chosen}
            onChange={(event) => {
              const binding = bindings.find((item) => item.id === event.target.value);
              set(key, binding && refOf(binding));
            }}
          >
            <option value="">{t('knowledgeModelNone')}</option>
            {chosen && !bindings.some((item) => item.id === chosen) && <option value={chosen}>{chosen}</option>}
            {bindings.map((item) => (
              <option key={String(item.id)} value={String(item.id)}>
                {String(item.id)}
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
  const all = notes && draft.folders === undefined;
  const id = useId();
  return (
    <section className="config-editor">
      <header className="editor-head">
        <div className="editor-title">
          <h2>{base ? name : t('knowledgeBaseNew')}</h2>
          <span className="tag">{driver}</span>
        </div>
        {writable && (
          <div className="editor-actions">
            {base && supports(api, 'configDeletion') && (
              <button
                type="button"
                className="danger"
                disabled={busy}
                onClick={() => {
                  if (confirm(t('knowledgeBaseDeleteConfirm', { name, count: granted.size })))
                    void change(() => deleteBase(api, knowledge, base), { service: serviceId });
                }}
              >
                {t('configDelete')}
              </button>
            )}
            <button
              type="button"
              className="primary"
              disabled={busy || !complete || same}
              onClick={async () => {
                const saving = { id: name, service: serviceId, parameters };
                if (await change(() => saveBase(api, knowledge, saving, recipes), { base: name }))
                  toast(t('configPublished'));
              }}
            >
              {t('save')}
            </button>
          </div>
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
          value={String(draft.description ?? '')}
          max={1024}
          change={(value) => set('description', value.trim() ? value : undefined)}
        />
      </div>
      {notes && base && found && (
        <p className={index?.error ? 'knowledge-index bad' : 'knowledge-index muted'}>
          {index?.error
            ? t('knowledgeIndexFailed', { code: index.error })
            : index && !building
              ? t('knowledgeIndexed', { notes: String(index.notes), passages: String(index.passages) })
              : index?.passages
                ? t('knowledgeIndexing', {
                    done: String(index.passages - index.waiting),
                    total: String(index.passages),
                  })
                : t('knowledgeIndexStarting')}
        </p>
      )}
      {scope && !(notes && found && !items.length) && (
        <Choices
          t={t}
          title={t(notes ? 'knowledgeFolders' : driver === 'RAGFlow' ? 'knowledgeDatasets' : 'knowledgeNamespaces')}
          busy={!found && !failed}
          failed={failed}
          retry={() => void read()}
          choices={items.map((item) => ({
            value: item.id,
            label: item.name || t('knowledgeArticles'),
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
      {driver === 'Elasticsearch' && (
        <div className="knowledge-fields">
          {text('index', 'articles')}
          <TextField
            label={label('textFields')}
            value={listOf('textFields').join(', ')}
            placeholder="title^2, body"
            split
            change={(value) =>
              set(
                'textFields',
                value
                  .split(/[,，\s]+/)
                  .map((item) => item.trim())
                  .filter(Boolean),
              )
            }
          />
          {text('titleField', 'title')}
          {text('urlField', 'url')}
          {text('locationField', 'section')}
        </div>
      )}
      <section className="overview-block">
        <h3>{t('knowledgeRecipes')}</h3>
        <div className="knowledge-recipes">
          {knowledge.families.map((family) => (
            <div key={String(family.id)}>
              <span>{String(family.id)}</span>
              <div className="chip-choices">
                {members(family).map((member) => (
                  <button
                    type="button"
                    key={member.name}
                    className="chip-choice"
                    disabled={!writable}
                    aria-pressed={recipes.has(member.label)}
                    onClick={() => {
                      const next = new Set(recipes);
                      if (!next.delete(member.label)) next.add(member.label);
                      setRecipes(next);
                    }}
                  >
                    {memberName(member.name)}
                  </button>
                ))}
              </div>
            </div>
          ))}
        </div>
      </section>
      <section className="overview-block">
        <h3>{t('knowledgeSettings')}</h3>
        <div className="knowledge-fields">
          {number('limit', 1, 50, true, '5')}
          {notes && (
            <>
              {model('embedding', knowledge.embeddings)}
              {model('rerank', knowledge.rerankers)}
            </>
          )}
          {driver === 'RAGFlow' && (
            <>
              {number('similarityThreshold', 0, 1, false, '0.2')}
              {number('vectorWeight', 0, 1, false, '0.3')}
              {number('candidates', 1, 1024, true, '1024')}
              {text('rerankModel')}
            </>
          )}
        </div>
        {driver === 'Elasticsearch' && (
          <div className="config-field">
            <label htmlFor={id}>{label('filter')}</label>
            <textarea
              id={id}
              rows={3}
              spellCheck={false}
              placeholder='{"term": {"status": "published"}}'
              value={filter ?? (draft.filter === undefined ? '' : JSON.stringify(draft.filter, null, 2))}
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
  if (driver !== FOLDERS) return parameters;
  const [embedding] = knowledge.embeddings,
    [reranker] = knowledge.rerankers;
  return {
    ...parameters,
    limit: 8,
    ...(embedding && { embedding: refOf(embedding) }),
    ...(reranker && { rerank: refOf(reranker) }),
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
        <p className="muted">{t('loading')}</p>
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
