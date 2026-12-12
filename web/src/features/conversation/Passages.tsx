import type { Translate } from '../../l10n.ts';

interface Passage {
  Text: string;
  Title?: string;
  Location?: string;
  Url?: string;
  Score?: number;
}
/** The passages a search of a knowledge base found; undefined for any other result. */
export function passagesOf(content: unknown): { base: string; passages: Passage[]; incomplete: boolean } | undefined {
  if (typeof content !== 'object' || content === null) return undefined;
  const { Base: base, Passages: passages, Incomplete: incomplete } = content as Record<string, unknown>;
  if (typeof base !== 'string' || !Array.isArray(passages)) return undefined;
  const valid = passages.every(
    (item: unknown) => typeof item === 'object' && item !== null && typeof (item as Passage).Text === 'string',
  );
  return valid ? { base, passages: passages as Passage[], incomplete: incomplete === true } : undefined;
}
/** Lines read from a file of a knowledge base. */
interface Read {
  Base: string;
  Path: string;
  StartLine: number;
  EndLine: number;
  TotalLines: number;
  Text: string;
  Truncated?: boolean;
  Url?: string;
}
/** The lines a read of a knowledge base returned; undefined for any other result. */
export function readOf(content: unknown): Read | undefined {
  if (typeof content !== 'object' || content === null) return undefined;
  const read = content as Partial<Read>;
  return typeof read.Base === 'string' &&
    typeof read.Path === 'string' &&
    typeof read.Text === 'string' &&
    typeof read.StartLine === 'number' &&
    typeof read.EndLine === 'number' &&
    typeof read.TotalLines === 'number'
    ? (read as Read)
    : undefined;
}
const linked = (url: string | undefined) => url !== undefined && /^https?:\/\//.test(url);

/** What a search of a knowledge base found: each passage under its document. */
export function Passages({ found, t }: { found: NonNullable<ReturnType<typeof passagesOf>>; t: Translate }) {
  return (
    <section className="passages">
      <p className="muted">
        {t('knowledgeFound', { Base: found.base, Count: found.passages.length })}
        {found.incomplete && ` · ${t('knowledgeIncomplete')}`}
      </p>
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

/** Lines read from a file of a knowledge base, with a link to them. */
export function ReadLines({ read, t }: { read: Read; t: Translate }) {
  return (
    <section className="passages">
      <p className="muted">
        {t('knowledgeRead', {
          Path: read.Path,
          Start: String(read.StartLine),
          End: String(read.EndLine),
          Total: String(read.TotalLines),
        })}
        {read.Truncated && ` · ${t('knowledgeReadTruncated')}`}
        {linked(read.Url) && (
          <>
            {' · '}
            <a href={read.Url} target="_blank" rel="noreferrer">
              {t('knowledgeOpen')}
            </a>
          </>
        )}
      </p>
      <pre>{read.Text}</pre>
    </section>
  );
}
