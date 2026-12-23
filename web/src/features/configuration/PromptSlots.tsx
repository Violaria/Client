import type { ProjectFileRequest, PromptPreview } from '@armillary/protocol';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { errorText } from '../../l10n.ts';
import { Failure } from '../../protocol.ts';
import { Combobox } from '../../app/Combobox.tsx';
import { Icon, Menu } from '../../app/Menu.tsx';
import { Select } from '../../app/Select.tsx';
import { Markdown } from '../conversation/Markdown.tsx';
import { Segments } from '../inspector/parts.tsx';
import { at, object, type Data } from './editor.ts';
import { OverrideMark, StringList, type Context } from './Fields.tsx';
import { RETRIEVAL } from './knowledge.ts';
import { LanguageLabel, promptLanguages, promptSelection } from './PromptLanguages.tsx';
import { newest } from './schema.ts';

const MAX_PARTS = 16;
/** The prompts a recipe can supply, each read by one part of the Host. */
const SLOTS = {
  System: 'recipeFieldSystem',
  Compact: 'recipeFieldCompact',
  CompactChunk: 'recipeFieldCompactChunk',
  Memory: 'recipePromptMemory',
  SourceMemory: 'recipePromptSourceMemory',
} as const;
/** Compaction checkpoints record one Prompt, so these are not composed. */
const SINGLE = new Set(['Compact', 'CompactChunk']);
const DEFAULT_FILES = ['AGENTS.md', 'ARMILLARY.md', 'ARMILLARY.local.md'];

/** A named row of the page: its title, then what it holds. */
function Slot({ title, field, children }: { title: ReactNode; field: string; children: ReactNode }) {
  return (
    <section className="prompt-slot" data-field={field}>
      <h3>{title}</h3>
      <div className="prompt-slot-body">{children}</div>
    </section>
  );
}

/** Every prompt of a recipe. */
export function PromptSlots({ context }: { context: Context }) {
  const { t } = context;
  const current = object(context.body.Prompts) ? context.body.Prompts : {};
  const names = [...Object.keys(SLOTS), ...Object.keys(current).filter((name) => !Object.hasOwn(SLOTS, name))];
  return (
    <div className="prompt-slots">
      {names.map((name) => {
        const key = SLOTS[name as keyof typeof SLOTS];
        return <PromptSlot key={name} context={context} slot={name} title={key ? t(key) : name} />;
      })}
    </div>
  );
}

/** One prompt as the texts it is made of, in order. A single Prompt is stored as a reference to it. */
function PromptSlot({ context, slot, title }: { context: Context; slot: string; title: string }) {
  const { t } = context;
  const path = ['Prompts', slot];
  const value = at(context.body, path);
  const binding = object(value) ? value : {};
  const parts: Data[] =
    binding.Mode === 'Compose' && Array.isArray(binding.Parts)
      ? binding.Parts.filter(object)
      : binding.Mode === 'Reference' && object(binding.Reference)
        ? [{ Prompt: binding.Reference }]
        : [];
  const prompts = newest(context.catalog.configs.Prompts);
  const bases = newest(context.catalog.configs.CapabilityBindings ?? []).filter(
    (item) => object(item.Capability) && item.Capability.Id === RETRIEVAL,
  );
  // A branch merges into its root, so it also clears what the root holds of another mode.
  const assign = (next: Data) => {
    const stale = context.override ? Object.keys(binding).filter((key) => !Object.hasOwn(next, key)) : [];
    context.set(path, { ...next, ...Object.fromEntries(stale.map((key) => [key, null])) });
  };
  const write = (next: Data[]) => {
    const [only] = next;
    if (!only) context.remove(path);
    else if (next.length === 1 && only.Prompt) assign({ Mode: 'Reference', Reference: only.Prompt });
    else assign({ Mode: 'Compose', Parts: next });
  };
  const replace = (index: number, part: Data) => write(parts.map((item, i) => (i === index ? part : item)));
  const move = (from: number, to: number) => {
    const next = [...parts];
    const [part] = next.splice(from, 1);
    if (part) next.splice(to, 0, part);
    write(next);
  };
  const invalid = context.errors.some((error) => path.every((key, i) => error[i] === key));
  const single = SINGLE.has(slot);
  const canAdd = parts.length === 0 || (!single && parts.length < MAX_PARTS);
  // Each part previews alone: a Prompt as a reference, a document as a composition of one.
  const preview = (part: Data, label: string) =>
    context.previewPrompt &&
    (object(part.Prompt) ? !!part.Prompt.Id : object(part.Document) && !!part.Document.Path) ? (
      <PreviewButton
        context={context}
        slot={slot}
        label={label}
        binding={
          object(part.Prompt) ? { Mode: 'Reference', Reference: part.Prompt } : { Mode: 'Compose', Parts: [part] }
        }
      />
    ) : (
      <span />
    );
  return (
    <Slot
      field={path.join('/')}
      title={
        <>
          {title}
          <OverrideMark context={context} path={path} />
        </>
      }
    >
      {parts.length > 0 && (
        <ol className="prompt-part-list" data-invalid={invalid || undefined}>
          {parts.map((part, index) => (
            <li key={index} className="prompt-part">
              <Icon name={part.Document ? 'memory' : 'text'} />
              {object(part.Document) ? (
                <DocumentPart
                  context={context}
                  document={part.Document}
                  bases={bases}
                  preview={preview(part, String(part.Document.Path ?? ''))}
                  write={(document) => replace(index, { Document: document })}
                />
              ) : (
                <PromptPart
                  context={context}
                  reference={object(part.Prompt) ? part.Prompt : {}}
                  prompts={prompts}
                  preview={preview(part, object(part.Prompt) ? String(part.Prompt.Id ?? '') : '')}
                  write={(prompt) => replace(index, { Prompt: prompt })}
                />
              )}
              <span className="prompt-part-actions">
                {parts.length > 1 && (
                  <>
                    <button
                      type="button"
                      className="icon-button turned"
                      disabled={index === 0}
                      aria-label={t('recipePartEarlier')}
                      title={t('recipePartEarlier')}
                      onClick={() => move(index, index - 1)}
                    >
                      <Icon name="back" />
                    </button>
                    <button
                      type="button"
                      className="icon-button turned"
                      disabled={index === parts.length - 1}
                      aria-label={t('recipePartLater')}
                      title={t('recipePartLater')}
                      onClick={() => move(index, index + 1)}
                    >
                      <Icon name="next" />
                    </button>
                  </>
                )}
                <button
                  type="button"
                  className="icon-button"
                  aria-label={t('configItemRemove', { Number: String(index + 1) })}
                  title={t('configItemRemove', { Number: String(index + 1) })}
                  onClick={() => write(parts.filter((_, i) => i !== index))}
                >
                  <Icon name="close" />
                </button>
              </span>
            </li>
          ))}
        </ol>
      )}
      {canAdd && (
        <div className="prompt-slot-foot">
          {parts.length === 0 && (
            <Segments
              label={title}
              value={binding.Mode === 'None' ? 'none' : 'unset'}
              items={[
                ['unset', t('recipePromptUnset')],
                ['none', t('recipeValueNone')],
              ]}
              choose={(mode) => (mode === 'none' ? assign({ Mode: 'None' }) : context.remove(path))}
            />
          )}
          {canAdd && (
            <Menu
              label={t('recipePartAdd')}
              className="prompt-part-add"
              content={
                <>
                  <p className="menu-title">{t('recipePartPrompt')}</p>
                  {prompts.map((prompt) => (
                    <button
                      key={String(prompt.Id)}
                      type="button"
                      onClick={() => write([...parts, { Prompt: promptSelection(prompt) }])}
                    >
                      {String(prompt.Id)}
                    </button>
                  ))}
                  {!single && bases.length > 0 && (
                    <>
                      <p className="menu-title">{t('recipePartDocument')}</p>
                      {bases.map((base) => (
                        <button
                          key={String(base.Id)}
                          type="button"
                          onClick={() => write([...parts, { Document: { Base: { Id: base.Id }, Path: '' } }])}
                        >
                          {String(base.Id)}
                        </button>
                      ))}
                    </>
                  )}
                </>
              }
            >
              <Icon name="plus" />
              {t('recipePartAdd')}
            </Menu>
          )}
        </div>
      )}
    </Slot>
  );
}

/** Opens the text of one part of a prompt as a Session would read it now. */
function PreviewButton({
  context,
  slot,
  label,
  binding,
}: {
  context: Context;
  slot: string;
  label: string;
  binding: Data;
}) {
  const { t } = context;
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        type="button"
        className="icon-button prompt-part-preview"
        aria-label={t('recipePromptPreview')}
        title={t('recipePromptPreview')}
        onClick={() => setOpen(true)}
      >
        <Icon name="eye" />
      </button>
      {open && (
        <PreviewDialog context={context} slot={slot} label={label} binding={binding} close={() => setOpen(false)} />
      )}
    </>
  );
}

/** Whether a document is Markdown by its name. */
const MARKDOWN_FILE = /\.(md|markdown)$/i;
/** Lines that only Markdown writes: headings, list items, table rows, fences and quotes. */
const MARKDOWN_SYNTAX = /^(#{1,6} |\s*[-*+] |\s*\d+\. |\|.*\||```|> )/m;

function PreviewDialog({
  context,
  slot,
  label,
  binding,
  close,
}: {
  context: Context;
  slot: string;
  label: string;
  binding: Data;
  close: () => void;
}) {
  const { t } = context;
  const dialog = useRef<HTMLDialogElement>(null);
  const [shown, setShown] = useState<{ result?: PromptPreview; error?: string } | null>(null);
  const [view, setView] = useState<'Rendered' | 'Source' | null>(null);
  const first = Array.isArray(binding.Parts) ? binding.Parts[0] : undefined;
  const document = object(first) ? first.Document : undefined;
  const content = shown?.result?.Content ?? '';
  const markdown = object(document) ? MARKDOWN_FILE.test(String(document.Path ?? '')) : MARKDOWN_SYNTAX.test(content);
  const shownView = view ?? (markdown ? 'Rendered' : 'Source');
  useEffect(() => dialog.current?.showModal(), []);
  useEffect(() => {
    let live = true;
    context.previewPrompt?.(slot, binding).then(
      (result) => live && setShown({ result }),
      (error: unknown) =>
        live && setShown({ error: error instanceof Failure ? errorText(t, error, error.message) : String(error) }),
    );
    return () => {
      live = false;
    };
    // The dialog shows the part as it was when it opened.
  }, []);
  return (
    <dialog
      ref={dialog}
      className="branch-dialog prompt-preview-dialog"
      onClose={close}
      onClick={(event) => event.target === dialog.current && dialog.current?.close()}
    >
      <header>
        <h3>{label}</h3>
        {shown?.result && (
          <span className="muted">{t('recipePromptPreviewLength', { Count: shown.result.Content.length })}</span>
        )}
        {shown?.result && (
          <Segments
            label={t('recipePromptPreviewView')}
            items={[
              ['Rendered', t('recipePromptPreviewRendered')],
              ['Source', t('recipePromptPreviewSource')],
            ]}
            value={shownView}
            choose={setView}
          />
        )}
        <button
          type="button"
          className="icon-button"
          aria-label={t('dismiss')}
          title={t('dismiss')}
          onClick={() => dialog.current?.close()}
        >
          <Icon name="close" />
        </button>
      </header>
      {!shown ? (
        <p className="muted">{t('loading')}</p>
      ) : shown.error ? (
        <p className="banner bad">{shown.error}</p>
      ) : (
        <div className="prompt-preview-body">
          {shownView === 'Rendered' ? <Markdown text={content} /> : <pre>{content}</pre>}
        </div>
      )}
    </dialog>
  );
}

/** A choice among configurations by ID, which keeps showing one that no longer exists. */
function Choice({
  label,
  value,
  items,
  choose,
}: {
  label: string;
  value: string;
  items: Data[];
  choose: (item: Data) => void;
}) {
  return (
    <Select
      value={value}
      aria-label={label}
      aria-invalid={!items.some((item) => String(item.Id) === value)}
      onChange={(event) => {
        const chosen = items.find((item) => String(item.Id) === event.target.value);
        if (chosen) choose(chosen);
      }}
    >
      {!items.some((item) => String(item.Id) === value) && <option value={value}>{value}</option>}
      {items.map((item) => (
        <option key={String(item.Id)} value={String(item.Id)}>
          {String(item.Id)}
        </option>
      ))}
    </Select>
  );
}

function PromptPart({
  context: { t, catalog },
  reference,
  prompts,
  preview,
  write,
}: {
  context: Context;
  reference: Data;
  prompts: Data[];
  preview: ReactNode;
  write: (reference: Data) => void;
}) {
  const { tags, language } = promptLanguages(catalog.configs.Prompts, reference);
  return (
    <>
      <span className="prompt-part-name">
        <Choice
          label={t('recipePartPrompt')}
          value={String(reference.Id ?? '')}
          items={prompts}
          choose={(prompt) => write(promptSelection(prompt, reference))}
        />
      </span>
      {preview}
      <span className="prompt-part-kind">
        {tags.length > 0 && (
          <Select
            value={language ?? ''}
            aria-label={t('promptLanguage')}
            aria-invalid={!language}
            onChange={(event) => write({ ...reference, Language: event.target.value })}
          >
            <option value="" disabled>
              {t('promptSelectLanguage')}
            </option>
            {tags.map((tag) => (
              <option key={tag} value={tag}>
                <LanguageLabel tag={tag} />
              </option>
            ))}
          </Select>
        )}
      </span>
    </>
  );
}

/** The files of each knowledge base, read once while the page is open. */
const documentLists = new Map<string, Promise<string[]>>();
function useDocuments(context: Context, base: string) {
  const [paths, setPaths] = useState<string[] | undefined>(undefined);
  useEffect(() => {
    const read = context.promptDocuments;
    if (!read || !base) return;
    let live = true;
    let list = documentLists.get(base);
    if (!list) {
      list = read(base);
      documentLists.set(base, list);
      list.catch(() => documentLists.delete(base));
    }
    list.then(
      (value) => live && setPaths(value),
      () => live && setPaths(undefined),
    );
    return () => {
      live = false;
    };
  }, [base]);
  return paths;
}

function DocumentPart({
  context,
  document,
  bases,
  preview,
  write,
}: {
  context: Context;
  document: Data;
  bases: Data[];
  preview: ReactNode;
  write: (document: Data) => void;
}) {
  const { t } = context;
  const path = typeof document.Path === 'string' ? document.Path : '';
  const base = object(document.Base) ? String(document.Base.Id) : '';
  const paths = useDocuments(context, base);
  return (
    <>
      <span className="prompt-part-name">
        <Combobox
          value={path}
          options={paths ?? []}
          placeholder={t('recipePartPath')}
          aria-label={t('recipePartPath')}
          aria-invalid={!path.trim() || (paths !== undefined && !paths.includes(path))}
          onChange={(next) => write({ ...document, Path: next })}
        />
      </span>
      {preview}
      <span className="prompt-part-kind">
        <Choice
          label={t('recipePartBase')}
          value={base}
          items={bases}
          choose={(chosen) => write({ ...document, Base: { Id: chosen.Id } })}
        />
      </span>
    </>
  );
}

/** The instruction files a workspace supplies to its Sessions. */
export function ProjectFiles({ context }: { context: Context }) {
  const { t } = context;
  const value = context.body.ProjectFiles;
  const request: ProjectFileRequest | undefined =
    object(value) && Array.isArray(value.Names) ? (value as unknown as ProjectFileRequest) : undefined;
  const mode = value === false ? 'off' : request ? 'custom' : 'default';
  return (
    <Slot
      field="ProjectFiles"
      title={
        <>
          {t('projectFiles')}
          <OverrideMark context={context} path={['ProjectFiles']} />
        </>
      }
    >
      <div className="prompt-slot-foot">
        <Segments
          label={t('projectFiles')}
          value={mode}
          items={[
            ['default', t('projectFilesDefault')],
            ['custom', t('projectFilesCustom')],
            ['off', t('projectFilesOff')],
          ]}
          choose={(next) => {
            if (next === 'default') context.remove(['ProjectFiles']);
            else if (next === 'off') context.set(['ProjectFiles'], false);
            else if (!request) context.set(['ProjectFiles'], { Names: [...DEFAULT_FILES], Ancestors: true });
          }}
        />
        {mode === 'default' && (
          <span className="project-default">
            <code>{DEFAULT_FILES.join(' · ')}</code>
            {t('projectFilesDefaultAncestors')}
          </span>
        )}
        {request && (
          <label className="prompt-slot-check">
            <input
              type="checkbox"
              checked={request.Ancestors === true}
              onChange={(event) => context.set(['ProjectFiles', 'Ancestors'], event.target.checked)}
            />
            {t('projectFileAncestors')}
          </label>
        )}
      </div>
      {request && (
        <StringList
          context={context}
          path={['ProjectFiles', 'Names']}
          label={<span className="sr-only">{t('projectFileNames')}</span>}
          value={request.Names}
          max={8}
        />
      )}
    </Slot>
  );
}
