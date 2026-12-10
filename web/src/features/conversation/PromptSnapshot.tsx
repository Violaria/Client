import { Select } from '../../app/Select.tsx';
import { useEffect, useState } from 'react';
import type { PromptDefinition, PromptSnapshot } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { displayPrompt, promptDiff } from './promptDiff.ts';
import type { PromptLine } from './promptDiff.ts';
import { readPrompt } from './snapshotClient.ts';

type Props = { api: Api; t: Translate; report: (error: unknown) => void };
type Comparison = { before: string; after: string; lines: PromptLine[] | null };
const prefixes = { equal: '  ', added: '+ ', removed: '- ' };

function ComparisonView({ value, t }: { value: Comparison; t: Translate }) {
  if (value.before === value.after) return <p>{t('promptComparisonEqual')}</p>;
  if (value.lines === null) {
    return (
      <div className="prompt-comparison-pair">
        <section>
          <h4>{t('promptComparisonBase')}</h4>
          <pre>{displayPrompt(value.before)}</pre>
        </section>
        <section>
          <h4>{t('promptComparisonTarget')}</h4>
          <pre>{displayPrompt(value.after)}</pre>
        </section>
      </div>
    );
  }
  return (
    <pre className="prompt-diff" aria-label={t('promptComparison')}>
      {value.lines.map(({ kind, text }, index) => (
        <span key={index} className={`prompt-line-${kind}`}>
          {prefixes[kind]}
          {displayPrompt(text)}
          {'\n'}
        </span>
      ))}
    </pre>
  );
}

export function PromptComparison({ api, report, reference, t }: Props & { reference: PromptSnapshot['reference'] }) {
  const [revision, setRevision] = useState(String(reference.revision));
  const [requested, setRequested] = useState<number>();
  const [pair, setPair] = useState<[PromptDefinition, PromptDefinition]>();
  const [language, setLanguage] = useState(reference.language ?? '');
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    if (requested === undefined) return;
    let current = true;
    Promise.all([readPrompt(api, reference), readPrompt(api, { id: reference.id, revision: requested })])
      .then(([before, after]) => {
        if (current) {
          setPair([before, after]);
          setLanguage(reference.language ?? '');
        }
      })
      .catch((error) => {
        if (current) {
          setFailed(true);
          report(error);
        }
      })
      .finally(() => {
        if (current) {
          setBusy(false);
          setRequested(undefined);
        }
      });
    return () => {
      current = false;
    };
  }, [api, reference.id, reference.revision, report, requested]);

  const before = reference.language === undefined ? pair?.[0].content : pair?.[0].variants?.[reference.language];
  const after = language ? pair?.[1].variants?.[language] : pair?.[1].content;
  const target = Number(revision);
  const valid = /^[1-9]\d*$/.test(revision) && Number.isSafeInteger(target);
  return (
    <div className="prompt-compare">
      <form
        onSubmit={(event) => {
          event.preventDefault();
          if (!valid || busy) return;
          setPair(undefined);
          setFailed(false);
          setBusy(true);
          setRequested(target);
        }}
      >
        <label>
          {t('promptCompareRevision')}
          <input
            inputMode="numeric"
            value={revision}
            disabled={busy}
            onChange={(event) => {
              setRevision(event.target.value);
              setPair(undefined);
              setFailed(false);
            }}
          />
        </label>
        <button disabled={!valid || busy}>{t('promptCompare')}</button>
      </form>
      {busy && <p role="status">{t('loading')}</p>}
      {failed && <p role="status">{t('promptComparisonUnavailable')}</p>}
      {pair && (
        <section>
          <label>
            {t('promptComparisonTarget')} · {pair[1].id}@{pair[1].revision}
            <Select value={language} onChange={(e) => setLanguage(e.target.value)}>
              {[
                ...new Set([reference.language ?? '', ...(pair[1].variants ? Object.keys(pair[1].variants) : [''])]),
              ].map((tag) => (
                <option key={tag} value={tag}>
                  {tag || t('promptUnlabelled')}
                </option>
              ))}
            </Select>
          </label>
          <p>
            {t('promptComparisonBase')} · {reference.id}@{reference.revision} ·{' '}
            {reference.language ?? t('promptUnlabelled')}
          </p>
          {before === undefined || after === undefined ? (
            <p>{t('promptLanguageMissing')}</p>
          ) : (
            <ComparisonView value={{ before, after, lines: promptDiff(before, after) }} t={t} />
          )}
        </section>
      )}
    </div>
  );
}

export function FrozenPrompt({ api, t, report, purpose, prompt }: Props & { purpose: string; prompt: PromptSnapshot }) {
  const { reference } = prompt;
  return (
    <article className="frozen-prompt">
      <h4>
        <code>{purpose}</code> ·{' '}
        <code>
          {reference.id}@{reference.revision} · {reference.language ?? t('promptUnlabelled')}
        </code>
      </h4>
      <p className="prompt-hash">
        SHA-256 · <code>{prompt.sha256}</code>
      </p>
      <details>
        <summary>{t('promptRendered')}</summary>
        <pre>{displayPrompt(prompt.content)}</pre>
      </details>
      {api.holds('configuration:read') && (
        <PromptComparison key={JSON.stringify(reference)} api={api} t={t} report={report} reference={reference} />
      )}
    </article>
  );
}
