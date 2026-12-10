import test from 'node:test';
import assert from 'node:assert/strict';
import { parseMarkdown, parseInline, safeHref } from '../src/features/conversation/markdown.ts';

test('replies keep their headings, lists, code and paragraphs', () => {
  const blocks = parseMarkdown(
    '我可以：\n\n*   **文件管理**：读取文件。\n*   **代码执行**：运行 `bash`。\n\n## 小结\n\n```rust\nfn main() {}\n```\n\n1. 一\n2. 二\n   - 子项\n\n---\n> 引用\n> 第二行',
  );
  assert.deepEqual(
    blocks.map((b) => b.kind),
    ['paragraph', 'list', 'heading', 'code', 'list', 'rule', 'quote'],
  );
  const list = blocks[1];
  assert.equal(list.ordered, false);
  assert.equal(list.items.length, 2);
  assert.deepEqual(list.items[0][0].children[0], { kind: 'strong', children: [{ kind: 'text', text: '文件管理' }] });
  assert.deepEqual(list.items[1][0].children.at(-2), { kind: 'code', text: 'bash' });
  assert.deepEqual(blocks[3], { kind: 'code', language: 'rust', text: 'fn main() {}' });
  const ordered = blocks[4];
  assert.equal(ordered.ordered, true);
  assert.equal(ordered.items.length, 2);
  assert.deepEqual(
    ordered.items[1].map((b) => b.kind),
    ['paragraph', 'list'],
  );
  assert.equal(blocks[6].children[0].children.filter((c) => c.kind === 'break').length, 1);
});

test('emphasis next to Chinese punctuation and links', () => {
  assert.deepEqual(parseInline('直接回答：**查不了。**'), [
    { kind: 'text', text: '直接回答：' },
    { kind: 'strong', children: [{ kind: 'text', text: '查不了。' }] },
  ]);
  assert.deepEqual(parseInline('我是 **Armillary**。'), [
    { kind: 'text', text: '我是 ' },
    { kind: 'strong', children: [{ kind: 'text', text: 'Armillary' }] },
    { kind: 'text', text: '。' },
  ]);
  assert.deepEqual(parseInline('snake_case_name 与 *斜体*'), [
    { kind: 'text', text: 'snake_case_name 与 ' },
    { kind: 'em', children: [{ kind: 'text', text: '斜体' }] },
  ]);
  assert.deepEqual(parseInline('[文档](https://example.org/a) 与 [脚本](javascript:alert(1))').slice(0, 2), [
    { kind: 'link', href: 'https://example.org/a', children: [{ kind: 'text', text: '文档' }] },
    { kind: 'text', text: ' 与 ' },
  ]);
  assert.equal(
    parseInline('[脚本](javascript:alert(1))').some((n) => n.kind === 'link'),
    false,
  );
  assert.deepEqual(parseInline('见 https://example.org/x。'), [
    { kind: 'text', text: '见 ' },
    { kind: 'link', href: 'https://example.org/x', children: [{ kind: 'text', text: 'https://example.org/x' }] },
    { kind: 'text', text: '。' },
  ]);
  assert.deepEqual(parseInline('a\\*b\\*'), [{ kind: 'text', text: 'a*b*' }]);
  assert.equal(safeHref('data:text/html,x'), undefined);
});

test('tables keep alignment and escaped pipes', () => {
  const [table] = parseMarkdown('| 名字 | 值 |\n|:--|--:|\n| a\\|b | `1` |\n| c |');
  assert.equal(table.kind, 'table');
  assert.deepEqual(table.align, ['left', 'right']);
  assert.deepEqual(table.rows[0][0], [{ kind: 'text', text: 'a|b' }]);
  assert.deepEqual(table.rows[1][1], []);
});

test('an unclosed fence keeps the rest as code while a reply streams', () => {
  assert.deepEqual(parseMarkdown('看：\n```\nlet x = 1;'), [
    { kind: 'paragraph', children: [{ kind: 'text', text: '看：' }] },
    { kind: 'code', language: '', text: 'let x = 1;' },
  ]);
});
