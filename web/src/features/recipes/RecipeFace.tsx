import { useEffect, useState, type CSSProperties } from 'react';
import type { RecipeContract } from '@armillary/protocol';
import type { Api } from '../../api.ts';
import { Icon, Menu } from '../../app/Menu.tsx';

/** Avatar images by digest, read once per page. */
const images = new Map<string, Promise<string>>();

function avatarUrl(api: Api, recipe: string, digest: string): Promise<string> {
  let image = images.get(digest);
  if (!image) {
    image = api.recipeAvatar(recipe).then((blob) => URL.createObjectURL(blob));
    image.catch(() => images.delete(digest));
    images.set(digest, image);
  }
  return image;
}

/** The family part of a Recipe name: `Aoidos@Celestial` is drawn from `Aoidos`. */
const initial = (name: string) => (name.split('@')[0] ?? name).slice(0, 1).toUpperCase();

/** A Recipe's avatar, or its initial on its colour. */
export function RecipeAvatar({
  api,
  name,
  contract,
  size = 'small',
}: {
  api: Api;
  name: string;
  contract?: RecipeContract | undefined;
  size?: 'small' | 'large';
}) {
  const avatar = contract?.Display?.Avatar;
  const [url, setUrl] = useState<string>();
  useEffect(() => {
    setUrl(undefined);
    if (!avatar) return;
    let current = true;
    avatarUrl(api, contract.Recipe.Id, avatar.Sha256)
      .then((value) => current && setUrl(value))
      .catch(() => undefined);
    return () => {
      current = false;
    };
  }, [api, avatar, contract?.Recipe.Id]);
  const style = { '--recipe-color': recipeColor(contract) } as CSSProperties;
  return (
    <span className={`recipe-avatar ${size}`} style={style} aria-hidden="true">
      {url ? <img src={url} alt="" /> : initial(name)}
    </span>
  );
}

/** A Recipe's colour, or the console's neutral tone. */
export function recipeColor(contract?: RecipeContract): string {
  return contract?.Display?.Color ?? 'var(--muted)';
}

/** The catalog entry of a Recipe name, matching `Name@root` to its bare name. */
export function contractOf(catalog: readonly RecipeContract[], name: string): RecipeContract | undefined {
  return catalog.find((entry) => entry.Recipe.Id === name || entry.Recipe.Id === `${name}@root`);
}

const shown = (id: string) => id.replace(/@root$/, '');

/** The Recipe a new Session runs with: its avatar and name open the Recipes, each branch under its family. */
export function RecipePicker({
  api,
  catalog,
  chosen,
  choose,
  label,
}: {
  api: Api;
  catalog: readonly RecipeContract[];
  chosen: string;
  choose: (id: string) => void;
  label: string;
}) {
  const families = new Set(catalog.map((entry) => entry.Recipe.Id).filter((id) => id.endsWith('@root')));
  return (
    <Menu
      label={label}
      className="recipe-picker"
      content={catalog.map((entry) => {
        const id = entry.Recipe.Id;
        const [family, branch] = id.split('@');
        const member = branch !== undefined && branch !== 'root' && families.has(`${family}@root`);
        return (
          <button
            key={id}
            type="button"
            className={member ? 'recipe-option member' : 'recipe-option'}
            aria-pressed={id === chosen}
            style={{ '--recipe-color': recipeColor(entry) } as CSSProperties}
            onClick={() => choose(id)}
          >
            <RecipeAvatar api={api} name={id} contract={entry} />
            <span>
              <strong>{member ? branch : shown(id)}</strong>
              {entry.Display?.Description && <small>{entry.Display.Description}</small>}
            </span>
          </button>
        );
      })}
    >
      <RecipeAvatar api={api} name={chosen} contract={contractOf(catalog, chosen)} />
      {shown(chosen)}
      <Icon name="expand" />
    </Menu>
  );
}
