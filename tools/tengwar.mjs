// Quenya in the Latin alphabet, written in the tengwar of the classical Quenya mode.
//
// Code points follow the Free Tengwar mapping (the private use area U+E000–U+E07F), which the bundled Alcarin Tengwar
// font uses. The tables below are the whole mode: a reviewer of the Quenya catalog changes a row here, not the code.

/** Consonants and clusters, longest first. Each maps to one tengwa, possibly with a mark below. */
const CONSONANTS = [
  ['ndy', ''], // ando with two dots below
  ['nty', ''], // anto with two dots below
  ['nqu', ''], // unque
  ['ngw', ''], // ungwe
  ['qu', ''], // quesse
  ['kw', ''],
  ['hw', ''], // hwesta
  ['ñw', ''], // nwalme
  ['nw', ''], // nwalme
  ['nd', ''], // ando
  ['mb', ''], // umbar
  ['ng', ''], // anga
  ['nt', ''], // anto
  ['mp', ''], // ampa
  ['nc', ''], // anca
  ['nk', ''],
  ['rd', ''], // arda
  ['ld', ''], // alda
  ['ss', ''], // esse
  ['th', ''], // thúle
  ['þ', ''],
  ['ch', ''], // aha
  ['ty', ''], // tinco with two dots below
  ['ny', ''], // númen with two dots below
  ['ly', ''], // lambe with two dots below
  ['ry', ''], // rómen with two dots below
  ['hy', ''], // aha with two dots below
  ['t', ''], // tinco
  ['p', ''], // parma
  ['c', ''], // calma
  ['k', ''],
  ['d', ''],
  ['b', ''],
  ['g', ''],
  ['f', ''], // formen
  ['x', ''], // calma, silme
  ['m', ''], // malta
  ['n', ''], // númen
  ['ñ', ''], // ñoldo
  ['v', ''], // vala
  ['w', ''], // vilya
  ['y', ''], // anna with two dots below
  ['l', ''], // lambe
  ['s', ''], // silme
  ['z', ''], // áre
];
/** R before a vowel is rómen, otherwise óre; h at the start of a word is hyarmen, otherwise aha. */
const ROMEN = '';
const ORE = '';
const HYARMEN = '';
const AHA = '';
/** Silme and esse turn over when they carry a vowel. */
const NUQUERNA = { '': '', '': '' };
/** The vowel marks, written over the consonant before the vowel. */
const TEHTAR = { a: '', e: '', i: '', o: '', u: '' };
const SHORT_CARRIER = '';
const LONG_CARRIER = '';
/** A doubled consonant is written once with a bar below. */
const DOUBLER = '';
/** Diphthongs: the second vowel becomes yanta or úre, which carries the first. */
const DIPHTHONGS = { ai: '', oi: '', ui: '', au: '', eu: '', iu: '' };
const LONG = { á: 'a', é: 'e', í: 'i', ó: 'o', ú: 'u' };
const PLAIN = { ä: 'a', ë: 'e', ï: 'i', ö: 'o', ü: 'u', â: 'a', ê: 'e', î: 'i', ô: 'o', û: 'u' };
const WORD = /[a-zñþáéíóúäëïöüâêîôû]+/giu;

/** One word of Quenya in tengwar. */
function word(latin) {
  const text = [...latin.toLowerCase()].map((letter) => PLAIN[letter] ?? letter).join('');
  let out = '';
  // The tengwa that may still take the mark of the vowel after it.
  let open = false;
  let at = 0;
  const vowelAt = (index) => /[aeiouáéíóú]/.test(text[index] ?? '');
  while (at < text.length) {
    const letter = text[at];
    if (LONG[letter]) {
      out += LONG_CARRIER + TEHTAR[LONG[letter]];
      open = false;
      at += 1;
      continue;
    }
    if (TEHTAR[letter]) {
      const pair = text.slice(at, at + 2);
      const mark = TEHTAR[letter];
      if (DIPHTHONGS[pair]) {
        out += DIPHTHONGS[pair] + mark;
        at += 2;
      } else {
        if (open) {
          // Silme and esse turn over to carry the mark.
          const last = out.at(-1);
          if (NUQUERNA[last]) out = out.slice(0, -1) + NUQUERNA[last];
          out += mark;
        } else out += SHORT_CARRIER + mark;
        at += 1;
      }
      open = false;
      continue;
    }
    if (letter === 'r') {
      const doubled = text[at + 1] === 'r';
      at += doubled ? 2 : 1;
      out += (vowelAt(at) ? ROMEN : ORE) + (doubled ? DOUBLER : '');
      open = true;
      continue;
    }
    if (letter === 'h' && !['w', 'y'].includes(text[at + 1] ?? '')) {
      out += at === 0 ? HYARMEN : AHA;
      at += 1;
      open = true;
      continue;
    }
    const match = CONSONANTS.find(([latin]) => text.startsWith(latin, at));
    if (!match) {
      out += letter;
      at += 1;
      open = false;
      continue;
    }
    const [spelling, tengwa] = match;
    at += spelling.length;
    out += tengwa;
    // A single consonant written twice is written once with a bar below.
    if (spelling.length === 1 && text[at] === spelling) {
      out += DOUBLER;
      at += 1;
    }
    open = true;
  }
  return out;
}

// Literal names, key labels and command vocabulary in the Quenya catalog. Keep them readable and copyable.
// Match whole words, including inside a command split across Fluent text elements by a variable.
const KEEP = new Set(
  `Android Armillarium Armillary Calls Cloud Confluence Contributor Driver Elasticsearch Exec Edit Git Group Halloween Hello
   Inspect Linux Local Locks Meta Models Name Notion Pause Project Protocol Python Read Return Takeover Unix Vim Walpurgis
   Web Write herdr localhost
   Alt Ctrl Delete Down Enter Esc Escape Shift Tab Up hjkl
   account activities after agent alias all applied approval approve arguments armillary ask attach auth auto autocompact
   before begin bindings bit branch call cancel candidate catalog catalogs choose clear collect compact config configure
   connect consumer continue create credential cron decide default delete deny destroy detach device discard draft email
   endian endpoint expected export file fires from fun gateway get health help hold https id import input inspect instance
   instances instructions join json key later limit list little location login managed mcp md messages ms name new next
   none not now number off owner password pending permissions pin plan probe programs providers publish recipe recipes
   reconcile recover remember remove replace repository research reset resolve retry revision run sandbox select send
   server session set settings setup show signal skill skip src stage start state status stop text token trust unknown
   update usage user validate value wake watch withdraw workflow workspace worktree wss`.split(/\s+/),
);
// The article i and the imperative particle á are words of Quenya, unlike isolated shortcut letters.
const kept = (latin) => KEEP.has(latin) || /^[a-hj-z]$/i.test(latin) || /\p{Lu}/u.test(latin.slice(1));

/** Quenya written in the Latin alphabet, as tengwar; names and everything that is not a Latin word are kept. */
export function quenyaTengwar(text) {
  return text.replace(WORD, (latin) => (kept(latin) ? latin : word(latin)));
}
