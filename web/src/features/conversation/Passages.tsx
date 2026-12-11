import type { Translate } from '../../l10n.ts';

interface Passage {
  Text: string;
  Title?: string;
  Location?: string;
  Url?: string;
  Score?: number;
}
/** The passages a search of a knowledge base found; undefined for any other result. */
export function passagesOf(content: unknown): { base: string; passages: Passage[] } | undefined {
  if (typeof content !== 'object' || content === null) return undefined;
  const { Base: base, Passages: passages } = content as Record<string, unknown>;
  if (typeof base !== 'string' || !Array.isArray(passages)) return undefined;
  const valid = passages.every(
    (item: unknown) => typeof item === 'object' && item !== null && typeof (item as Passage).Text === 'string',
  );
  return valid ? { base, passages: passages as Passage[] } : undefined;
}
const linked = (url: string | undefined) => url !== undefined && /^https?:\/\//.test(url);

/** What a search of a knowledge base found: each passage under its document. */
export function Passages({ found, t }: { found: NonNullable<ReturnType<typeof passagesOf>>; t: Translate }) {
  return (
    <section className="passages">
      <p className="muted">{t('knowledgeFound', { Base: found.base, Count: found.passages.length })}</p>
      <ol>
        {found.passages.map((passage, index) => {
          const title = passage.Title ?? passage.Location ?? passage.Url ?? String(index + 1);
          return (
            <li key={index}>
              <details>
                <summary>
                  <span className="passage-title">{title}</span>
                  {passage.Location && passage.Location !== title && (
                    <span className="passage-location">{passage.Location}</span>
                  )}
                  {passage.Score !== undefined && <span className="passage-score">{passage.Score.toFixed(2)}</span>}
                </summary>
                {linked(passage.Url) && (
                  <a href={passage.Url} target="_blank" rel="noreferrer">
                    {t('knowledgeOpen')}
                  </a>
                )}
                <pre>{passage.Text}</pre>
              </details>
            </li>
          );
        })}
      </ol>
    </section>
  );
}
