import { useMemo, type ReactNode } from 'react';
import { parseMarkdown, type Block, type Inline } from './markdown.ts';

function inline(nodes: Inline[]): ReactNode[] {
  return nodes.map((node, i) => {
    switch (node.kind) {
      case 'text':
        return node.text;
      case 'code':
        return <code key={i}>{node.text}</code>;
      case 'strong':
        return <strong key={i}>{inline(node.children)}</strong>;
      case 'em':
        return <em key={i}>{inline(node.children)}</em>;
      case 'del':
        return <del key={i}>{inline(node.children)}</del>;
      case 'link':
        return (
          <a key={i} href={node.href} target="_blank" rel="noreferrer noopener">
            {inline(node.children)}
          </a>
        );
      case 'break':
        return <br key={i} />;
    }
  });
}

function blocks(nodes: Block[]): ReactNode[] {
  return nodes.map((node, i) => {
    switch (node.kind) {
      case 'heading': {
        const Tag = `h${Math.min(node.level + 2, 6)}` as 'h3';
        return <Tag key={i}>{inline(node.children)}</Tag>;
      }
      case 'paragraph':
        return <p key={i}>{inline(node.children)}</p>;
      case 'code':
        return (
          <pre key={i} className="md-code" data-language={node.language || undefined}>
            <code>{node.text}</code>
          </pre>
        );
      case 'quote':
        return <blockquote key={i}>{blocks(node.children)}</blockquote>;
      case 'list': {
        const items = node.items.map((item, j) => <li key={j}>{blocks(item)}</li>);
        return node.ordered ? (
          <ol key={i} start={node.start === 1 ? undefined : node.start}>
            {items}
          </ol>
        ) : (
          <ul key={i}>{items}</ul>
        );
      }
      case 'table':
        return (
          <div key={i} className="md-table">
            <table>
              <thead>
                <tr>
                  {node.head.map((cell, c) => (
                    <th key={c} style={{ textAlign: node.align[c] ?? undefined }}>
                      {inline(cell)}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {node.rows.map((row, r) => (
                  <tr key={r}>
                    {row.map((cell, c) => (
                      <td key={c} style={{ textAlign: node.align[c] ?? undefined }}>
                        {inline(cell)}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        );
      case 'rule':
        return <hr key={i} />;
    }
  });
}

/** A reply drawn from its Markdown. */
export function Markdown({ text }: { text: string }) {
  const tree = useMemo(() => parseMarkdown(text), [text]);
  return <div className="markdown">{blocks(tree)}</div>;
}
