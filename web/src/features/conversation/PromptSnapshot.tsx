import { Icon } from '../../app/Menu.tsx';
import { Select } from '../../app/Select.tsx';
import { Fold } from '../inspector/parts.tsx';
import { useEffect, useState } from 'react';
import type { PromptDefinition, PromptSnapshot, PromptVersionRef } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import type { Translate } from '../../l10n.ts';
import { displayPrompt, promptDiff } from './promptDiff.ts';
import type { PromptLine } from './promptDiff.ts';
import { readPrompt } from './snapshotClient.ts';
import { Waiting } from '../../app/Placeholder.tsx';
import { frozenVersion, promptSource } from '../agents/frozenComposition.ts';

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

export function PromptComparison({ api, report, reference, t }: Props & { reference: PromptVersionRef }) {
  const [revision, setRevision] = useState(String(reference.Revision));
  const [requested, setRequested] = useState<number>();
  const [pair, setPair] = useState<[PromptDefinition, PromptDefinition]>();
  const [language, setLanguage] = useState(reference.Language ?? '');
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    if (requested === undefined) return;
    let current = true;
    Promise.all([readPrompt(api, reference), readPrompt(api, { Id: reference.Id, Revision: requested })])
      .then(([before, after]) => {
        if (current) {
          setPair([before, after]);
          setLanguage(reference.Language ?? '');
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
  }, [api, reference.Id, reference.Revision, report, requested]);

  const before = reference.Language === undefined ? pair?.[0].Content : pair?.[0].Variants?.[reference.Language];
  const after = language ? pair?.[1].Variants?.[language] : pair?.[1].Content;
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
      {busy && <Waiting t={t} />}
      {failed && <p role="status">{t('promptComparisonUnavailable')}</p>}
      {pair && (
        <section>
          <label>
            {t('promptComparisonTarget')} · {pair[1].Id}@{pair[1].Revision}
            <Select value={language} onChange={(e) => setLanguage(e.target.value)}>
              {[
                ...new Set([reference.Language ?? '', ...(pair[1].Variants ? Object.keys(pair[1].Variants) : [''])]),
              ].map((tag) => (
                <option key={tag} value={tag}>
                  {tag || t('promptUnlabelled')}
                </option>
              ))}
            </Select>
          </label>
          <p>
            {t('promptComparisonBase')} · {reference.Id}@{reference.Revision} ·{' '}
            {reference.Language ?? t('promptUnlabelled')}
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
  const { Reference: reference, Parts: parts } = prompt;
  const compare = (reference: PromptVersionRef) =>
    api.holds('Configuration:Read') && (
      <Fold label={t('promptCompare')}>
        <PromptComparison key={JSON.stringify(reference)} api={api} t={t} report={report} reference={reference} />
      </Fold>
    );
  return (
    <details className="frozen-prompt" name="frozen-prompt">
      <summary>
        <span className="info-text">
          <span className="info-title">{purpose}</span>
          <small>{promptSource(prompt)}</small>
        </span>
        {reference?.Language && <span className="tag">{reference.Language}</span>}
        {parts && <span className="tag">{t('promptComposed')}</span>}
        <Icon name="next" />
      </summary>
      {parts && (
        <ol className="prompt-parts">
          {parts.map((part, index) =>
            part.Prompt ? (
              <li key={index}>
                <Icon name="text" />
                <code>{frozenVersion(part.Prompt)}</code>
                {part.Prompt.Language && <span className="tag">{part.Prompt.Language}</span>}
                {compare(part.Prompt)}
              </li>
            ) : (
              part.Document && (
                <li key={index}>
                  <Icon name="memory" />
                  <code>
                    {part.Document.Base.Id} · {part.Document.Path}
                  </code>
                  <small title={part.Document.Sha256}>{part.Document.Sha256.slice(0, 12)}</small>
                </li>
              )
            ),
          )}
        </ol>
      )}
      <pre>{displayPrompt(prompt.Content)}</pre>
      {reference && compare(reference)}
    </details>
  );
}
