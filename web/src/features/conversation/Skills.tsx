import { useId, useState } from 'react';
import type { KeyboardEvent } from 'react';
import type { SkillDefinition } from '@armillary/protocol';
import { skillCatalog } from './skills.ts';
import type { Snapshot } from '../../protocol.ts';

interface Menu {
  id: string;
  open: boolean;
  items: [string, SkillDefinition][];
  index: number;
  pick: (alias: string) => void;
  hover: (index: number) => void;
  keyDown: (event: KeyboardEvent<HTMLTextAreaElement>) => void;
}

/**
 * The skill commands a Session offers, as a menu that opens while the draft is a `/` and the start of a skill alias.
 * Arrow keys move, Enter or Tab picks, Escape closes it for the current draft.
 */
export function useSlashMenu(snapshot: Snapshot | null, draft: string, edit: (text: string) => void): Menu {
  const id = useId();
  const [index, setIndex] = useState(0);
  const [closed, setClosed] = useState<string>();
  const query = /^\/([^\s/]*)$/u.exec(draft)?.[1];
  const items =
    query === undefined || closed === draft
      ? []
      : Object.entries(skillCatalog(snapshot))
          .filter(
            ([alias, skill]) => skill.UserInvocable !== false && alias.toLowerCase().startsWith(query.toLowerCase()),
          )
          .sort(([a], [b]) => a.localeCompare(b));
  const at = Math.min(index, Math.max(items.length - 1, 0));
  const pick = (alias: string) => {
    edit(`/${alias} `);
    setIndex(0);
  };
  return {
    id,
    open: items.length > 0,
    items,
    index: at,
    pick,
    hover: setIndex,
    keyDown(event) {
      if (!items.length) return;
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
        event.preventDefault();
        setIndex((at + (event.key === 'ArrowDown' ? 1 : items.length - 1)) % items.length);
      } else if ((event.key === 'Enter' && !event.shiftKey) || event.key === 'Tab') {
        event.preventDefault();
        pick(items[at]![0]);
      } else if (event.key === 'Escape') {
        event.preventDefault();
        setClosed(draft);
      }
    },
  };
}

export function SlashMenu({ menu }: { menu: Menu }) {
  if (!menu.open) return null;
  return (
    <ul id={menu.id} className="slash-menu" role="listbox">
      {menu.items.map(([alias, skill], i) => (
        <li key={alias} role="option" aria-selected={i === menu.index}>
          <button
            type="button"
            tabIndex={-1}
            onMouseDown={(event) => event.preventDefault()}
            onMouseEnter={() => menu.hover(i)}
            onClick={() => menu.pick(alias)}
          >
            <span className="slash-name">/{alias}</span>
            {skill.ArgumentHint && <span className="slash-hint">{skill.ArgumentHint}</span>}
            <span className="slash-description">{skill.Description}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}
