import { useState } from 'react';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { Select } from '../../app/Select.tsx';
import { PromptComparison } from '../conversation/PromptSnapshot.tsx';
import { displayPrompt } from '../conversation/promptDiff.ts';
import { object, type Data } from './editor.ts';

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
  const variants = object(version.variants) ? version.variants : undefined;
  const [language, select] = useState(Object.keys(variants ?? {})[0]);
  const reference = { id: String(version.id), revision: Number(version.revision), language };
  return (
    <section>
      {language && variants ? (
        <label>
          {t('language')}
          <Select value={language} onChange={(event) => select(event.target.value)}>
            {Object.keys(variants).map((tag) => (
              <option key={tag}>{tag}</option>
            ))}
          </Select>
        </label>
      ) : (
        <p>{t('promptUnlabelled')}</p>
      )}
      <pre className="history-body">{displayPrompt(String(language ? variants?.[language] : version.content))}</pre>
      <PromptComparison key={language ?? ''} reference={reference} api={api} report={report} t={t} />
    </section>
  );
}
