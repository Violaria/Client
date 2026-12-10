/**
 * The Markdown that models write in replies: headings, paragraphs, emphasis, code, lists, quotes, tables,
 * rules and links. The parser returns a tree that the transcript draws as elements; text is never read as HTML.
 */
export type Inline =
  | { kind: 'text'; text: string }
  | { kind: 'code'; text: string }
  | { kind: 'strong' | 'em' | 'del'; children: Inline[] }
  | { kind: 'link'; href: string; children: Inline[] }
  | { kind: 'break' };

export type Block =
  | { kind: 'heading'; level: number; children: Inline[] }
  | { kind: 'paragraph'; children: Inline[] }
  | { kind: 'code'; language: string; text: string }
  | { kind: 'quote'; children: Block[] }
  | { kind: 'list'; ordered: boolean; start: number; items: Block[][] }
  | { kind: 'table'; align: ('left' | 'center' | 'right' | null)[]; head: Inline[][]; rows: Inline[][][] }
  | { kind: 'rule' };

const FENCE = /^ {0,3}(`{3,}|~{3,})\s*([^`\s]*)[^`]*$/;
const HEADING = /^ {0,3}(#{1,6})(?:[ \t]+(.*?))?(?:[ \t]+#+)?[ \t]*$/;
const RULE = /^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/;
const QUOTE = /^ {0,3}> ?(.*)$/;
const ITEM = /^( {0,3})([-*+]|\d{1,9}[.)])([ \t]+|$)(.*)$/;
const ROW = /^\s*\|?(.*?)\|?\s*$/;
const DIVIDER = /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/;

/** Links the transcript opens: web and mail addresses only. */
export function safeHref(href: string): string | undefined {
  return /^(https?:|mailto:)/i.test(href) ? href : undefined;
}

function cells(line: string): string[] {
  const inner = ROW.exec(line)?.[1] ?? line;
  const out: string[] = [];
  let cell = '';
  for (let i = 0; i < inner.length; i++) {
    if (inner[i] === '\\' && inner[i + 1] === '|') {
      cell += '|';
      i++;
    } else if (inner[i] === '|') {
      out.push(cell.trim());
      cell = '';
    } else cell += inner[i];
  }
  out.push(cell.trim());
  return out;
}

function starts(line: string): boolean {
  return FENCE.test(line) || HEADING.test(line) || RULE.test(line) || QUOTE.test(line) || ITEM.test(line);
}

/** The blocks of `source`. */
export function parseMarkdown(source: string): Block[] {
  const lines = source.replace(/\r\n?/g, '\n').replace(/\t/g, '    ').split('\n');
  const at = (n: number) => lines[n] ?? '';
  const blocks: Block[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = at(i);
    if (!line.trim()) {
      i++;
      continue;
    }
    const fence = FENCE.exec(line);
    if (fence) {
      const close = new RegExp(`^ {0,3}${fence[1]![0] === '`' ? '`' : '~'}{${fence[1]!.length},}\\s*$`);
      const body: string[] = [];
      i++;
      while (i < lines.length && !close.test(at(i))) body.push(at(i++));
      i++;
      blocks.push({ kind: 'code', language: fence[2]!, text: body.join('\n') });
      continue;
    }
    const heading = HEADING.exec(line);
    if (heading) {
      blocks.push({ kind: 'heading', level: heading[1]!.length, children: parseInline(heading[2] ?? '') });
      i++;
      continue;
    }
    if (RULE.test(line)) {
      blocks.push({ kind: 'rule' });
      i++;
      continue;
    }
    if (QUOTE.test(line)) {
      const body: string[] = [];
      while (i < lines.length && at(i).trim() && QUOTE.test(at(i))) body.push(QUOTE.exec(at(i++))![1]!);
      blocks.push({ kind: 'quote', children: parseMarkdown(body.join('\n')) });
      continue;
    }
    const item = ITEM.exec(line);
    if (item) {
      const ordered = /\d/.test(item[2]!);
      const start = ordered ? Number.parseInt(item[2]!, 10) : 1;
      const items: Block[][] = [];
      while (i < lines.length) {
        const current = ITEM.exec(at(i));
        if (!current || /\d/.test(current[2]!) !== ordered) break;
        const indent = current[1]!.length + current[2]!.length + Math.min(current[3]!.length || 1, 4);
        const body = [current[4]!];
        i++;
        while (i < lines.length) {
          const next = at(i);
          const lead = next.length - next.trimStart().length;
          if (!next.trim()) {
            // A blank line continues the item only when indented content follows it.
            const after = lines.slice(i + 1).find((l) => l.trim());
            if (after !== undefined && after.length - after.trimStart().length >= indent) {
              body.push('');
              i++;
              continue;
            }
            break;
          }
          if (lead >= indent) body.push(next.slice(indent));
          else if (lead >= 2 && ITEM.test(next.trimStart())) body.push(next.trimStart());
          else if (!starts(next) && body.at(-1)?.trim()) body.push(next.trim());
          else break;
          i++;
        }
        items.push(parseMarkdown(body.join('\n')));
        while (i < lines.length && !at(i).trim() && ITEM.test(lines.slice(i).find((l) => l.trim()) ?? '')) i++;
      }
      blocks.push({ kind: 'list', ordered, start, items });
      continue;
    }
    if (line.includes('|') && i + 1 < lines.length && DIVIDER.test(at(i + 1))) {
      const head = cells(line);
      const align = cells(at(i + 1)).map((c) =>
        c.startsWith(':') && c.endsWith(':') ? 'center' : c.endsWith(':') ? 'right' : c.startsWith(':') ? 'left' : null,
      );
      const rows: Inline[][][] = [];
      i += 2;
      while (i < lines.length && at(i).trim() && at(i).includes('|')) {
        const row = cells(at(i++));
        rows.push(head.map((_, c) => parseInline(row[c] ?? '')));
      }
      blocks.push({ kind: 'table', align, head: head.map((c) => parseInline(c)), rows });
      continue;
    }
    const body: string[] = [];
    while (i < lines.length && at(i).trim() && (body.length === 0 || !starts(at(i)))) body.push(at(i++).trim());
    blocks.push({ kind: 'paragraph', children: parseInline(body.join('\n')) });
  }
  return blocks;
}

const INLINE =
  /(`+)([\s\S]*?[^`])\1(?!`)|\*\*(?=\S)([\s\S]*?\S)\*\*|__(?=\S)([\s\S]*?\S)__(?![\p{L}\p{N}])|~~(?=\S)([\s\S]*?\S)~~|\*(?=[^\s*])([\s\S]*?[^\s*])\*|(?<![\p{L}\p{N}_])_(?=[^\s_])([\s\S]*?[^\s_])_(?![\p{L}\p{N}_])|\[([^\]\n]+)\]\(<?([^)\s>]+)>?(?:\s+"[^"]*")?\)|(https?:\/\/[^\s<>]*[^\s<>.,;:!?'"()\[\]{}。，、；：！？）」』】])|\\([\\`*_{}\[\]()#+\-.!|~>])|( {2,}|\\)\n|\n/u;

/** The inline content of a paragraph, heading or table cell. */
export function parseInline(source: string): Inline[] {
  const out: Inline[] = [];
  const text = (value: string) => {
    if (!value) return;
    const last = out.at(-1);
    if (last?.kind === 'text') last.text += value;
    else out.push({ kind: 'text', text: value });
  };
  let rest = source;
  while (rest) {
    const m = INLINE.exec(rest);
    if (!m) {
      text(rest);
      break;
    }
    text(rest.slice(0, m.index));
    rest = rest.slice(m.index + m[0].length);
    if (m[1] !== undefined) {
      const code = m[2]!.replace(/\n/g, ' ');
      out.push({ kind: 'code', text: /^ .*[^ ].* $/.test(code) ? code.slice(1, -1) : code });
    } else if (m[3] !== undefined || m[4] !== undefined)
      out.push({ kind: 'strong', children: parseInline(m[3] ?? m[4]!) });
    else if (m[5] !== undefined) out.push({ kind: 'del', children: parseInline(m[5]) });
    else if (m[6] !== undefined || m[7] !== undefined) out.push({ kind: 'em', children: parseInline(m[6] ?? m[7]!) });
    else if (m[8] !== undefined) {
      const href = safeHref(m[9]!);
      if (href) out.push({ kind: 'link', href, children: parseInline(m[8]) });
      else out.push(...parseInline(m[8]));
    } else if (m[10] !== undefined) out.push({ kind: 'link', href: m[10], children: [{ kind: 'text', text: m[10] }] });
    else if (m[11] !== undefined) text(m[11]);
    else out.push({ kind: 'break' });
  }
  return out;
}
