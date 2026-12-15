# Interface languages

Each folder here is one interface language of Armillary CLI and the web console: `locales/<tag>/messages.ftl`, in
[Fluent](https://projectfluent.org/fluent/guide/). English (`en`) is the reference. A message a catalog lacks is
shown in English, so a language can be published while its translation is still in progress. English, Simplified
Chinese and Latin are complete in every release.

## Start a language

```sh
node tools/locales.mjs --new fr Français
```

The tag is a BCP 47 tag: the language, then the script and the region where they matter. The planned tags:

| Language            | Tag       | Note                                                             |
| ------------------- | --------- | ---------------------------------------------------------------- |
| French              | `fr`      |                                                                  |
| German              | `de`      |                                                                  |
| Spanish             | `es`      |                                                                  |
| Portuguese          | `pt-BR`   | Brazilian usage, also selected by an unqualified `pt` tag         |
| Portuguese          | `pt-PT`   | European Portuguese                                             |
| Italian             | `it`      |                                                                  |
| Russian             | `ru`      |                                                                  |
| Greek               | `el`      |                                                                  |
| Traditional Chinese | `zh-Hant` | Taiwan usage; Taiwan, Hong Kong and Macao select it              |
| Japanese            | `ja`      |                                                                  |
| Arabic              | `ar`      | Right to left                                                    |
| Hebrew              | `he`      | Right to left                                                    |
| Persian             | `fa`      | Right to left                                                    |
| Sanskrit            | `sa`      | Devanagari                                                       |
| Quenya              | `qya`     | Latin letters; the web console shows it in tengwar as `qya-Teng` |

`languageName` is the name of the language in the language itself. The folder appears in both clients the next time
the catalogs are generated; nothing else in the source changes.

## Translate

Copy messages from `locales/en/messages.ftl` and translate their text.

- Keep every key and every `{ $Argument }` as English writes them. A message may leave out an argument; it may not add
  one.
- A selection on `{ $Count -> … }` uses the plural categories of the language (`zero`, `one`, `two`, `few`, `many`,
  `other`, as CLDR defines them for it) and marks one variant as the default with `*`.
- Brand names (Armillary, Armillary CLI, Armillarium), commands, option names, JSON keys, identifiers and file names
  stay as English writes them. Shared terms follow [glossary/README.md](glossary/README.md); add a column for the
  language there.
- The interface is written in a formal, written register: every sentence names its object and its state. Labels are
  nouns or verbs in the infinitive or imperative form the language uses for buttons.
- Dates are written `YYYY-MM-DD HH:mm UTC` in every language.

Write the catalog in the order of the English one, so a later comparison shows what changed.

## Progress

```sh
npm run -s generate                       # every catalog: messages missing, and messages the same as English
node tools/locales.mjs --report fr        # the keys of both, one per line
npm run -s test                           # every language: names, arguments, fallback
```

A message the same as English is either untranslated or a word the language takes as it is (`JSON`, `MCP`). The report
lists both; the translator decides.

## Scripts

The web console shows every language. Right-to-left languages mirror the page: navigation, sidebars and the order of
controls follow the reading direction, while code, paths and identifiers keep theirs. Han characters take the forms of
the language (Simplified, Traditional or Japanese).

Terminals draw some scripts unreliably: those written from right to left, those whose letters join or reorder
(Devanagari, Thai and others), and tengwar. A terminal client shows such a language in English; its list is
`COMPLEX_SCRIPTS` in `tools/locales.mjs`.

## Quenya

Write `qya/messages.ftl` in the Latin alphabet with its accents (`á é í ó ú`, `ë` at the end of a word). Terminals show
it so. The generator writes the same catalog in tengwar of the classical mode as `qya-Teng` for the web console, with
the bundled Alcarin Tengwar font (SIL Open Font License, [fonts/AlcarinTengwar-OFL.txt](../web/src/fonts/AlcarinTengwar-OFL.txt)).
Names and words with a capital after their first letter stay in Latin letters. The mode itself, one row per tengwa,
is the tables at the top of `tools/tengwar.mjs`; a reviewer of the Quenya catalog corrects a spelling there.
