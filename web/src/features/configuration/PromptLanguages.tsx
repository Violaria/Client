import { useState } from 'react';
import { Select } from '../../app/Select.tsx';
import type { Context } from './Fields.tsx';
import { object, type Data, type Path } from './editor.ts';

export function PromptBodies({ context }: { context: Context }) {
  const { body, t } = context;
  const variants = object(body.variants) ? body.variants : undefined;
  const [active, select] = useState('');
  const [tag, setTag] = useState('');
  const languages = Object.keys(variants ?? {});
  const selected = languages.includes(active) ? active : (languages[0] ?? '');
  const validTag =
    /^[a-z0-9]+(?:-[a-z0-9]+)*$/i.test(tag) && !languages.some((v) => v.toLowerCase() === tag.toLowerCase());
  return (
    <fieldset className="config-group">
      <legend>{t('fieldContent')}</legend>
      {variants && selected && (
        <label>
          {t('language')}
          <Select value={selected} onChange={(event) => select(event.target.value)}>
            {languages.map((v) => (
              <option key={v}>{v}</option>
            ))}
          </Select>
        </label>
      )}
      {(!variants || selected) && (
        <label data-field={variants ? `variants/${selected}` : 'content'}>
          {variants ? selected : t('promptUnlabelled')}
          <textarea
            rows={14}
            value={String(variants ? (variants[selected] ?? '') : (body.content ?? ''))}
            onChange={(event) => context.set(variants ? ['variants', selected] : ['content'], event.target.value)}
          />
        </label>
      )}
      {variants && selected && (
        <button type="button" disabled={languages.length === 1} onClick={() => context.remove(['variants', selected])}>
          {t('configRemoveField', { name: selected })}
        </button>
      )}
      {context.catalog.promptLanguageVariants && (
        <div>
          <label>
            {t('promptLanguageTag')}
            <input value={tag} placeholder="zh-CN" onChange={(event) => setTag(event.target.value.trim())} />
          </label>
          <button
            type="button"
            disabled={!validTag}
            onClick={() => {
              const { content, ...rest } = body;
              context.set([], { ...rest, variants: { ...variants, [tag]: variants ? '' : (content ?? '') } });
              select(tag);
              setTag('');
            }}
          >
            {t(variants ? 'promptAddLanguage' : 'promptAssignLanguage')}
          </button>
        </div>
      )}
    </fieldset>
  );
}

export function promptSelection(prompt: Data, current?: Data) {
  const language =
    typeof current?.language === 'string' && object(prompt.variants)
      ? Object.keys(prompt.variants).find((tag) => tag.toLowerCase() === String(current.language).toLowerCase())
      : undefined;
  return { id: prompt.id, revision: prompt.revision, ...(language ? { language } : {}) };
}

export function PromptLanguageChoice({ context, path, reference }: { context: Context; path: Path; reference?: Data }) {
  if (!reference) return null;
  const versions = context.catalog.configs.prompts.filter((p) => p.id === reference.id);
  const prompt = versions.find((p) => p.revision === reference.revision);
  const tags = object(prompt?.variants) ? Object.keys(prompt.variants) : [];
  const language = tags.find((tag) => tag.toLowerCase() === String(reference.language ?? '').toLowerCase());
  return (
    <>
      {versions.length > 1 && (
        <label>
          {context.t('columnVersion')}
          <Select
            value={String(reference.revision)}
            onChange={(e) => {
              const next = versions.find((p) => String(p.revision) === e.target.value);
              if (next) context.set(path, promptSelection(next, reference));
            }}
          >
            {versions.map((p) => (
              <option key={String(p.revision)}>{String(p.revision)}</option>
            ))}
          </Select>
        </label>
      )}
      {tags.length > 0 && (
        <label>
          {context.t('language')}
          <Select
            value={language ?? ''}
            aria-invalid={!language}
            onChange={(event) => context.set([...path, 'language'], event.target.value)}
          >
            <option value="" disabled>
              {context.t('promptSelectLanguage')}
            </option>
            {tags.map((tag) => (
              <option key={tag}>{tag}</option>
            ))}
          </Select>
        </label>
      )}
    </>
  );
}
