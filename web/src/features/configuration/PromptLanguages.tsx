import { useEffect, useRef, useState } from 'react';
import { Menu } from '../../app/Menu.tsx';
import { Select } from '../../app/Select.tsx';
import type { Context } from './Fields.tsx';
import { object, type Data, type Path } from './editor.ts';
import { confirmAction } from '../../app/Confirm.tsx';

/** Languages offered when a language is added, each named in its own language. */
const LANGUAGES: ReadonlyArray<[string, string]> = [
  ['zh-CN', '简体中文'],
  ['zh-TW', '繁體中文'],
  ['en', 'English'],
  ['ja', '日本語'],
  ['ko', '한국어'],
  ['fr', 'Français'],
  ['de', 'Deutsch'],
  ['es', 'Español'],
  ['it', 'Italiano'],
  ['pt', 'Português'],
  ['ru', 'Русский'],
  ['la', 'Latina'],
];

/** The name of a language in its own language, or nothing for a tag outside the list. */
export function languageName(tag: string) {
  return LANGUAGES.find(([known]) => known.toLowerCase() === tag.toLowerCase())?.[1];
}

/** A language as an option or a tab: its own name, then its tag. */
export function LanguageLabel({ tag }: { tag: string }) {
  const name = languageName(tag);
  return name ? (
    <>
      {name} <span className="language-tag">{tag}</span>
    </>
  ) : (
    <span className="language-tag">{tag}</span>
  );
}

/** The variable names a prompt text uses, in the order they first appear. */
function usedVariables(texts: unknown[]) {
  const names: string[] = [];
  for (const text of texts)
    for (const match of String(text ?? '').matchAll(/\{\{([^}]*)\}\}/g)) {
      const name = (match[1] ?? '').trim();
      if (name && !names.includes(name)) names.push(name);
    }
  return names;
}

function VariableForm({ declared, add, t }: { declared: string[]; add: (name: string) => void; t: Context['t'] }) {
  const [name, setName] = useState('');
  const input = useRef<HTMLInputElement>(null);
  const valid = !!name && !declared.includes(name);
  // The name field takes the focus each time the box opens.
  useEffect(() => {
    const box = input.current?.closest('[popover]');
    const focus = (event: Event) => {
      if ((event as ToggleEvent).newState === 'open') input.current?.focus();
    };
    box?.addEventListener('toggle', focus);
    return () => box?.removeEventListener('toggle', focus);
  }, []);
  return (
    <form
      className="prompt-variable-form"
      onSubmit={(event) => {
        event.preventDefault();
        if (!valid) return;
        add(name);
        setName('');
      }}
    >
      <label>
        {t('promptVariableName')}
        <input ref={input} value={name} spellCheck={false} onChange={(event) => setName(event.target.value.trim())} />
      </label>
      <button type="submit" disabled={!valid}>
        {t('promptAddVariable')}
      </button>
    </form>
  );
}

export function PromptBodies({ context }: { context: Context }) {
  const { body, t } = context;
  const variants = object(body.Variants) ? body.Variants : undefined;
  const [active, select] = useState('');
  const languages = Object.keys(variants ?? {});
  const selected = languages.includes(active) ? active : (languages[0] ?? '');
  const available = LANGUAGES.filter(([tag]) => !languages.some((v) => v.toLowerCase() === tag.toLowerCase()));
  const declared = Array.isArray(body.Variables) ? body.Variables.map(String) : [];
  const undeclared = usedVariables(variants ? Object.values(variants) : [body.Content]).filter(
    (name) => !declared.includes(name),
  );
  const declare = (name: string) => context.set(['Variables'], [...declared, name]);
  const add = (tag: string) => {
    const { Content: content, ...rest } = body;
    context.set([], { ...rest, Variants: { ...variants, [tag]: variants ? '' : (content ?? '') } });
    select(tag);
  };
  const addLabel = t(variants ? 'promptAddLanguage' : 'promptAssignLanguage');
  return (
    <section className="prompt-bodies">
      <h3>{t('fieldContent')}</h3>
      <div className="prompt-sheet" data-first={!variants || selected === languages[0] || undefined}>
        <div className="prompt-tabs" role="tablist" aria-label={t('promptLanguage')}>
          {variants ? (
            languages.map((tag) => (
              <div key={tag} className="prompt-tab" data-active={tag === selected || undefined}>
                <button type="button" role="tab" aria-selected={tag === selected} onClick={() => select(tag)}>
                  <LanguageLabel tag={tag} />
                </button>
                {languages.length > 1 && (
                  <button
                    type="button"
                    className="prompt-tab-close"
                    title={t('promptRemoveLanguage', { Name: languageName(tag) ?? tag })}
                    aria-label={t('promptRemoveLanguage', { Name: languageName(tag) ?? tag })}
                    onClick={async () => {
                      const name = languageName(tag) ?? tag;
                      if (
                        await confirmAction(
                          t('promptRemoveLanguageConfirm', { Name: name }),
                          t('promptRemoveLanguage', { Name: name }),
                        )
                      )
                        context.remove(['Variants', tag]);
                    }}
                  >
                    <svg viewBox="0 0 16 16" aria-hidden="true">
                      <path d="M4.5 4.5l7 7M11.5 4.5l-7 7" />
                    </svg>
                  </button>
                )}
              </div>
            ))
          ) : (
            <div className="prompt-tab" data-active>
              <button type="button" role="tab" aria-selected>
                {t('promptUnlabelled')}
              </button>
            </div>
          )}
          {context.catalog.promptLanguageVariants && available.length > 0 && (
            <Menu
              icon="plus"
              label={addLabel}
              className="prompt-language-add"
              content={
                <>
                  <p className="menu-title">{addLabel}</p>
                  {available.map(([tag]) => (
                    <button key={tag} type="button" onClick={() => add(tag)}>
                      <LanguageLabel tag={tag} />
                    </button>
                  ))}
                </>
              }
            />
          )}
        </div>
        {(!variants || selected) && (
          <textarea
            className="prompt-body"
            role="tabpanel"
            data-field={variants ? `Variants/${selected}` : 'Content'}
            aria-label={variants ? selected : t('fieldContent')}
            spellCheck={false}
            value={String(variants ? (variants[selected] ?? '') : (body.Content ?? ''))}
            onChange={(event) => context.set(variants ? ['Variants', selected] : ['Content'], event.target.value)}
          />
        )}
      </div>
      <div className="prompt-variables" data-field="Variables" role="group" aria-label={t('fieldVariables')}>
        <span className="prompt-variables-label">{t('fieldVariables')}</span>
        {declared.map((name, index) => (
          <span key={name} className="prompt-variable">
            <code>{`{{${name}}}`}</code>
            <button
              type="button"
              title={t('configItemRemove', { Number: String(index + 1) })}
              aria-label={`${t('configItemRemove', { Number: String(index + 1) })} · ${name}`}
              onClick={() => context.remove(['Variables', index])}
            >
              <svg viewBox="0 0 16 16" aria-hidden="true">
                <path d="M4 4l8 8M12 4l-8 8" />
              </svg>
            </button>
          </span>
        ))}
        {undeclared.map((name) => (
          <button
            key={name}
            type="button"
            className="prompt-variable undeclared"
            title={t('promptDeclareVariable', { Name: name })}
            onClick={() => declare(name)}
          >
            <code>{`{{${name}}}`}</code>
            <svg viewBox="0 0 16 16" aria-hidden="true">
              <path d="M8 3.5v9M3.5 8h9" />
            </svg>
          </button>
        ))}
        <Menu
          icon="plus"
          panel
          label={t('promptAddVariable')}
          className="prompt-variable-add"
          content={<VariableForm declared={declared} add={declare} t={t} />}
        />
      </div>
    </section>
  );
}

export function promptSelection(prompt: Data, current?: Data) {
  const language =
    typeof current?.Language === 'string' && object(prompt.Variants)
      ? Object.keys(prompt.Variants).find((tag) => tag.toLowerCase() === String(current.Language).toLowerCase())
      : undefined;
  return { Id: prompt.Id, ...(language ? { Language: language } : {}) };
}

/** The languages of the Prompt a reference names, and the one it takes. */
export function promptLanguages(prompts: Data[], reference: Data) {
  // A reference names its prompt by ID and follows its newest revision.
  const prompt = prompts
    .filter((p) => p.Id === reference.Id)
    .reduce<Data | undefined>((a, p) => (!a || Number(p.Revision) > Number(a.Revision) ? p : a), undefined);
  const tags = object(prompt?.Variants) ? Object.keys(prompt.Variants) : [];
  // A reference without a language takes the prompt's only language.
  const language =
    tags.find((tag) => tag.toLowerCase() === String(reference.Language ?? '').toLowerCase()) ??
    (reference.Language === undefined && tags.length === 1 ? tags[0] : undefined);
  return { tags, language };
}

export function PromptLanguageChoice({ context, path, reference }: { context: Context; path: Path; reference?: Data }) {
  if (!reference) return null;
  const { tags, language } = promptLanguages(context.catalog.configs.Prompts, reference);
  return (
    <>
      {tags.length > 0 && (
        <label>
          {context.t('promptLanguage')}
          <Select
            value={language ?? ''}
            aria-invalid={!language}
            onChange={(event) => context.set([...path, 'Language'], event.target.value)}
          >
            <option value="" disabled>
              {context.t('promptSelectLanguage')}
            </option>
            {tags.map((tag) => (
              <option key={tag} value={tag}>
                <LanguageLabel tag={tag} />
              </option>
            ))}
          </Select>
        </label>
      )}
    </>
  );
}
