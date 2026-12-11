import { useState } from 'react';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Select } from '../../app/Select.tsx';
import { PromptComparison } from '../conversation/PromptSnapshot.tsx';
import { displayPrompt } from '../conversation/promptDiff.ts';
import { object, type Data } from './editor.ts';
import { LanguageLabel } from './PromptLanguages.tsx';

export function PromptHistory({
  version,
  api,
  report,
  t,
}: {
  version: Data;
  api: Api;
  report: (error: unknown) => void;
  t: Translate;
}) {
  const variants = object(version.Variants) ? version.Variants : undefined;
  const [language, select] = useState(Object.keys(variants ?? {})[0]);
  const reference = { Id: String(version.Id), Revision: Number(version.Revision), Language: language };
  return (
    <section>
      {language && variants ? (
        <label>
          {t('promptLanguage')}
          <Select value={language} onChange={(event) => select(event.target.value)}>
            {Object.keys(variants).map((tag) => (
              <option key={tag} value={tag}>
                <LanguageLabel tag={tag} />
              </option>
            ))}
          </Select>
        </label>
      ) : (
        <p>{t('promptUnlabelled')}</p>
      )}
      <pre className="history-body">{displayPrompt(String(language ? variants?.[language] : version.Content))}</pre>
      <PromptComparison key={language ?? ''} reference={reference} api={api} report={report} t={t} />
    </section>
  );
}
