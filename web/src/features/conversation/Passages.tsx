import type { Translate } from '../../l10n.ts';

interface Passage {
  text: string;
  title?: string;
  location?: string;
  url?: string;
  score?: number;
}
/** The passages a search of a knowledge base found; undefined for any other result. */
export function passagesOf(content: unknown): { base: string; passages: Passage[] } | undefined {
  if (typeof content !== 'object' || content === null) return undefined;
  const { base, passages } = content as Record<string, unknown>;
  if (typeof base !== 'string' || !Array.isArray(passages)) return undefined;
  const valid = passages.every(
    (item: unknown) => typeof item === 'object' && item !== null && typeof (item as Passage).text === 'string',
  );
  return valid ? { base, passages: passages as Passage[] } : undefined;
}
const linked = (url: string | undefined) => url !== undefined && /^https?:\/\//.test(url);

/** What a search of a knowledge base found: each passage under its document. */
export function Passages({ found, t }: { found: NonNullable<ReturnType<typeof passagesOf>>; t: Translate }) {
  return (
    <section className="passages">
      <p className="muted">{t('knowledgeFound', { base: found.base, count: found.passages.length })}</p>
      <ol>
        {found.passages.map((passage, index) => {
          const title = passage.title ?? passage.location ?? passage.url ?? String(index + 1);
          return (
            <li key={index}>
              <details>
                <summary>
                  <span className="passage-title">{title}</span>
                  {passage.location && passage.location !== title && (
                    <span className="passage-location">{passage.location}</span>
                  )}
                  {passage.score !== undefined && <span className="passage-score">{passage.score.toFixed(2)}</span>}
                </summary>
                {linked(passage.url) && (
                  <a href={passage.url} target="_blank" rel="noreferrer">
                    {t('knowledgeOpen')}
                  </a>
                )}
                <pre>{passage.text}</pre>
              </details>
            </li>
          );
        })}
      </ol>
    </section>
  );
}
