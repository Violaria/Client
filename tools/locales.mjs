import { readFileSync, writeFileSync, mkdirSync, readdirSync, existsSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';
import { parse, serialize, FluentSerializer, Transformer } from '@fluent/syntax';
import { quenyaTengwar } from './tengwar.mjs';

// A language is a folder under locales/ that holds a messages.ftl. English is the default language and the reference:
// every other catalog may lack messages, which are then shown in English, but may not add any, and a message uses only
// the arguments of its English one. Its variants follow the plural categories of its own language.
//
//   node tools/locales.mjs                    check every catalog and write the generated sources
//   node tools/locales.mjs --check            fail when a generated source is stale
//   node tools/locales.mjs --new <tag> <name> start a catalog for a language, named in its own language
//   node tools/locales.mjs --report <tag>     list the messages of a language that are missing or the same as English
const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const DEFAULT = 'en';
// The languages every release translates in full.
const COMPLETE = ['en', 'zh-Hans', 'la'];
// Catalogs written by the generator from another: the language they are written in, and how.
const DERIVED = { 'qya-Teng': { from: 'qya', write: quenyaTengwar } };
// Presentation only. Folders still determine which languages are available.
const MENU_ORDER = [
  'zh-Hans', 'zh-Hant', 'en', 'ja',
  'fr', 'de', 'es', 'pt-BR', 'pt-PT', 'it', 'ru', 'el',
  'ar', 'he', 'fa',
  'la', 'sa', 'qya', 'qya-Teng',
];
// Scripts terminals do not draw reliably: those written from right to left, those whose letters join or reorder, and
// those outside Unicode. Terminal clients show such a language in English; the web console shows it.
const COMPLEX_SCRIPTS = new Set([
  'Arab',
  'Hebr',
  'Syrc',
  'Thaa',
  'Nkoo',
  'Adlm',
  'Rohg',
  'Deva',
  'Beng',
  'Guru',
  'Gujr',
  'Orya',
  'Taml',
  'Telu',
  'Knda',
  'Mlym',
  'Sinh',
  'Thai',
  'Laoo',
  'Khmr',
  'Mymr',
  'Tibt',
  'Mong',
  'Teng',
]);
const TAG = /^[a-z]{2,3}(-[A-Z][a-z]{3})?(-([A-Z]{2}|[0-9]{3}))?$/;
const check = process.argv.includes('--check');

const start = process.argv.indexOf('--new');
if (start >= 0) {
  const [tag, ...name] = process.argv.slice(start + 1);
  if (!tag || !TAG.test(tag) || !name.length)
    throw Error('Usage: node tools/locales.mjs --new <tag> <name in its own language>');
  const path = resolve(root, `locales/${tag}/messages.ftl`);
  if (existsSync(path)) throw Error(`locales/${tag}/messages.ftl exists`);
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(
    path,
    `# ${name.join(' ')}. Translate the messages of locales/en/messages.ftl; a message left out is shown in English.\n` +
      `languageName = ${name.join(' ')}\n`,
  );
  console.log(`Started locales/${tag}/messages.ftl.`);
}

const sources = readdirSync(resolve(root, 'locales'), { withFileTypes: true })
  .filter((entry) => entry.isDirectory() && existsSync(resolve(root, 'locales', entry.name, 'messages.ftl')))
  .map((entry) => entry.name);
if (!sources.includes(DEFAULT)) throw Error(`locales/${DEFAULT}/messages.ftl is missing`);
for (const tag of sources) if (!TAG.test(tag)) throw Error(`${tag}: not a BCP 47 language tag`);

/** The text elements of a catalog rewritten by `write`; keys, arguments and variant names are kept. */
function rewrite(text, write) {
  class Writer extends Transformer {
    visitTextElement(node) {
      node.value = write(node.value);
      return node;
    }
    visitStringLiteral(node) {
      node.value = write(node.value);
      return node;
    }
  }
  const resource = parse(text, { withSpans: false });
  new Writer().visit(resource);
  return serialize(resource);
}

const texts = Object.fromEntries(
  sources.map((tag) => [tag, readFileSync(resolve(root, `locales/${tag}/messages.ftl`), 'utf8')]),
);
for (const [tag, { from, write }] of Object.entries(DERIVED)) if (texts[from]) texts[tag] = rewrite(texts[from], write);
const tags = [
  ...MENU_ORDER.filter((tag) => Object.hasOwn(texts, tag)),
  ...Object.keys(texts).filter((tag) => !MENU_ORDER.includes(tag)).sort(),
];
const catalogTexts = Object.fromEntries(tags.map((tag) => [tag, texts[tag]]));

/** The messages of one catalog: for each key, its arguments and its text. */
function inspect(tag) {
  const keys = {};
  const values = {};
  const serializer = new FluentSerializer();
  for (const entry of parse(texts[tag], { withSpans: false }).body) {
    if (entry.type === 'Comment' || entry.type === 'GroupComment' || entry.type === 'ResourceComment') continue;
    if (entry.type === 'Junk') throw Error(`${tag}: invalid Fluent near ${JSON.stringify(entry.content.slice(0, 60))}`);
    if (entry.type !== 'Message' || entry.attributes.length) throw Error(`${tag}: unsupported Fluent syntax`);
    const key = entry.id.name;
    if (key in keys) throw Error(`${tag}: duplicate ${key}`);
    const params = {};
    function walk(node) {
      if (!node || typeof node !== 'object') return;
      if (node.type === 'VariableReference') params[node.id.name] = node.id.name === 'Count' ? 'number' : 'string';
      if (node.type === 'FunctionReference' || node.type === 'TermReference')
        throw Error(`${tag}: ${key}: unsupported runtime function or term`);
      if (node.type === 'SelectExpression' && !node.variants.some((variant) => variant.default))
        throw Error(`${tag}: ${key}: a selection without a default variant`);
      for (const child of Object.values(node)) {
        if (Array.isArray(child)) child.forEach(walk);
        else if (typeof child === 'object') walk(child);
      }
    }
    walk(entry.value);
    keys[key] = Object.fromEntries(Object.entries(params).sort());
    values[key] = serializer.serializeEntry(entry).replace(/^[^=]*=/, '');
  }
  return { keys, values };
}

const catalogs = Object.fromEntries(tags.map((tag) => [tag, inspect(tag)]));
const reference = catalogs[DEFAULT].keys;
const missing = {};
const same = {};
const names = {};
for (const tag of tags) {
  const { keys, values } = catalogs[tag];
  if (!('languageName' in keys)) throw Error(`${tag}: languageName is missing`);
  names[tag] = values.languageName.trim();
  for (const [key, params] of Object.entries(keys)) {
    if (!(key in reference)) throw Error(`${tag}: ${key} is not an English message`);
    for (const name of Object.keys(params))
      if (!(name in reference[key])) throw Error(`${tag}: ${key} uses $${name}, which its English message lacks`);
  }
  missing[tag] = Object.keys(reference).filter((key) => !(key in keys));
  same[tag] = tag === DEFAULT ? [] : Object.keys(keys).filter((key) => values[key] === catalogs[DEFAULT].values[key]);
  if (COMPLETE.includes(tag) && missing[tag].length)
    throw Error(`${tag}: missing ${missing[tag].slice(0, 5).join(', ')}${missing[tag].length > 5 ? ', …' : ''}`);
}
/** The script a language is written in: its own subtag, else the likely one, else Latin. */
const script = (tag) => new Intl.Locale(tag).maximize().script ?? 'Latn';
const direction = (tag) => {
  const locale = new Intl.Locale(tag);
  return (locale.getTextInfo?.() ?? locale.textInfo)?.direction ?? 'ltr';
};
/** The languages a terminal shows: the others are shown in English there. */
const terminal = tags.filter((tag) => direction(tag) === 'ltr' && !COMPLEX_SCRIPTS.has(script(tag)));

const pascal = (s) => s[0].toUpperCase() + s.slice(1);
// One row per message: the variant, its arguments and its Fluent key. The macro declares the enum and the function
// that gives the key and arguments of a message, so the generated source is a table and no function grows with it.
let rust = `// Generated by tools/locales.mjs.
use fluent_bundle::{FluentArgs, FluentValue};
fn Arguments<'a, const Count: usize>(Pairs: [(&'static str, FluentValue<'a>); Count]) -> FluentArgs<'a> {
    let mut Collected = FluentArgs::new();
    for (Name, Value) in Pairs {
        Collected.set(Name, Value);
    }
    Collected
}
macro_rules! Messages {
    ($($Variant:ident $({ $($Field:ident($Name:literal): $Kind:ty),* })? => $Key:literal,)*) => {
        pub enum Message<'a> {
            $($Variant $({ $($Field: $Kind),* })?,)*
        }
        impl<'a> Message<'a> {
            pub fn Parts(self) -> (&'static str, FluentArgs<'a>) {
                match self {
                    $(Self::$Variant $({ $($Field),* })? => (
                        $Key,
                        Arguments([$($(($Name, FluentValue::from($Field)),)*)?]),
                    ),)*
                }
            }
        }
    };
}
Messages! {
`;
let ts = '// Generated by tools/locales.mjs.\nexport interface MessageArgs {\n';
for (const [key, params] of Object.entries(reference)) {
  const fields = Object.entries(params);
  rust += `    ${pascal(key)}${fields.length ? ' { ' + fields.map(([k, t]) => `${pascal(k)}("${k}"): ${t === 'number' ? 'u64' : "&'a str"}`).join(', ') + ' }' : ''} => "${key}",\n`;
  ts += `  '${key}': { ${fields.map(([k, t]) => `${k}: ${t}`).join('; ')} };\n`;
}
rust += '}\n';
ts += '}\n';

const languagesRust = `// Generated by tools/locales.mjs from the folders under locales/.
//! The interface languages a terminal shows: one for each folder under
//! \`locales/\` whose script terminals draw reliably.

/// The tags of the available languages in menu order.
pub const Languages: [&str; ${terminal.length}] = [${terminal.map((tag) => `"${tag}"`).join(', ')}];
/// The name of each language in its own language.
pub const LanguageNames: [&str; ${terminal.length}] = [${terminal.map((tag) => JSON.stringify(names[tag])).join(', ')}];
/// The message catalog of each language.
pub const Catalogs: [&str; ${terminal.length}] = [
${terminal.map((tag) => `    include_str!("../../locales/${tag}/messages.ftl"),`).join('\n')}
];
/// Position of the default language, in which every missing message is shown.
pub const DefaultLanguagePosition: usize = ${terminal.indexOf(DEFAULT)};
/// The language of an interface whose settings and environment name none.
pub const DefaultLanguage: &str = "${DEFAULT}";
`;
const catalogsTs = `// Generated by tools/locales.mjs from the folders under locales/.
/** Each interface language: its tag, its name in its own language, and its reading direction. */
export const languages = ${JSON.stringify(
  tags.map((tag) => ({ tag, name: names[tag], dir: direction(tag) })),
  null,
  2,
)} as const;
/** The language in which every missing message is shown. */
export const defaultLanguage = '${DEFAULT}';
export const catalogs = ${JSON.stringify(catalogTexts, null, 2)} as const;
`;

// Formatting uses the same pinned Rust toolchain as the client.
function rustfmt(source) {
  const formatted = spawnSync('rustfmt', ['--edition', '2024'], { input: source, encoding: 'utf8' });
  if (formatted.status !== 0) throw Error(formatted.stderr);
  return formatted.stdout;
}
const outputs = {
  'cli/src/Messages.rs': rustfmt(rust),
  'core/src/Languages.rs': rustfmt(languagesRust),
  'web/src/messages.ts': ts,
  'web/src/catalogs.ts': catalogsTs,
};
for (const [path, text] of Object.entries(outputs)) {
  const target = resolve(root, path);
  if (check) {
    if (!existsSync(target) || readFileSync(target, 'utf8') !== text) throw Error(`Stale generated file: ${path}`);
  } else {
    mkdirSync(dirname(target), { recursive: true });
    writeFileSync(target, text);
  }
}
console.log(`Verified ${Object.keys(reference).length} shared messages in ${tags.length} languages.`);
for (const tag of tags.filter((tag) => missing[tag].length || same[tag].length))
  console.log(
    `  ${tag}: ${missing[tag].length} missing, ${same[tag].length} the same as English` +
      (terminal.includes(tag) ? '' : '; terminals show it in English'),
  );
const asked = process.argv.indexOf('--report');
if (asked >= 0) {
  const tag = process.argv[asked + 1];
  if (!tags.includes(tag)) throw Error(`${tag}: no such language`);
  for (const key of missing[tag]) console.log(`missing\t${key}`);
  for (const key of same[tag]) console.log(`same\t${key}`);
}
