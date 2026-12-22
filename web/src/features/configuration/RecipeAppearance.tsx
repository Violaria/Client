import { useEffect, useState, type CSSProperties } from 'react';
import { Icon, Menu } from '../../app/Menu.tsx';
import { toast } from '../../app/Toast.tsx';
import { object } from './editor.ts';
import { OverrideMark, type Context } from './Fields.tsx';

/** Colours drawn from the night dial and its seasons. */
const SWATCHES = ['#e0bb63', '#c9d3e8', '#7fa8ff', '#5fd3a6', '#f2a65a', '#ff9db0', '#b49cff', '#ff7b7b'];
const AVATAR_BYTES = 65_536;
const AVATAR_SIDES = [512, 384, 256, 128];
const MEDIA = ['image/png', 'image/webp', 'image/jpeg'];
const HEX = /^#[0-9a-f]{6}$/;

/** An image that fits is stored as it is; any other is cropped to a centred square and scaled down until it fits. */
async function avatarImage(file: File): Promise<Blob> {
  const image = await createImageBitmap(file);
  try {
    if (MEDIA.includes(file.type) && file.size <= AVATAR_BYTES) return file;
    const crop = Math.min(image.width, image.height);
    const canvas = document.createElement('canvas');
    const encode = (type: string) => new Promise<Blob | null>((done) => canvas.toBlob(done, type, 0.9));
    for (const limit of AVATAR_SIDES) {
      const side = Math.min(limit, crop);
      canvas.width = canvas.height = side;
      const drawing = canvas.getContext('2d');
      if (!drawing) break;
      drawing.imageSmoothingQuality = 'high';
      drawing.drawImage(image, (image.width - crop) / 2, (image.height - crop) / 2, crop, crop, 0, 0, side, side);
      // A browser without a WebP encoder answers with PNG, which keeps transparency too.
      const blob = await encode('image/webp');
      if (blob && blob.size <= AVATAR_BYTES) return blob;
    }
    throw new Error('The avatar cannot be encoded');
  } finally {
    image.close();
  }
}

/** The avatar beside a Recipe's name; it opens the avatar, colour and description for editing. */
export function RecipeAppearance({ context, name }: { context: Context; name: string }) {
  const { t } = context;
  const display = object(context.body.Display) ? context.body.Display : {};
  const avatar = object(display.Avatar) ? display.Avatar : undefined;
  const color = typeof display.Color === 'string' ? display.Color : '';
  const [hex, setHex] = useState(color);
  useEffect(() => setHex(color), [color]);
  const write = (key: string, value: unknown) => {
    if (value !== undefined) context.set(['Display', key], value);
    else if (Object.keys(display).some((other) => other !== key)) context.remove(['Display', key]);
    else context.remove(['Display']);
  };
  const upload = async (file: File) => {
    try {
      const image = await avatarImage(file);
      const bytes = new Uint8Array(await image.arrayBuffer());
      let text = '';
      for (const byte of bytes) text += String.fromCharCode(byte);
      write('Avatar', { MediaType: image.type, Data: btoa(text) });
    } catch {
      toast(t('recipeAvatarUnreadable'), 'bad');
    }
  };
  const source = avatar ? `data:${String(avatar.MediaType)};base64,${String(avatar.Data)}` : undefined;
  const style = { '--recipe-color': color || 'var(--muted)' } as CSSProperties;
  const picture = source ? <img src={source} alt="" /> : (name.split('@')[0] ?? name).slice(0, 1).toUpperCase();
  return (
    <Menu
      panel
      label={t('recipeAppearance')}
      className="recipe-face-button"
      content={
        <div className="recipe-appearance">
          <div className="recipe-appearance-face">
            <label className="recipe-avatar huge" style={style} title={t('recipeAvatarUpload')}>
              {picture}
              <span className="recipe-avatar-upload">
                <Icon name="import" />
              </span>
              <input
                type="file"
                className="sr-only"
                accept="image/*"
                aria-label={t('recipeAvatarUpload')}
                onChange={(event) => {
                  const file = event.target.files?.[0];
                  event.target.value = '';
                  if (file) void upload(file);
                }}
              />
            </label>
            <div>
              <strong>{name}</strong>
              <OverrideMark context={context} path={['Display']} />
              {avatar && (
                <button type="button" className="quiet" onClick={() => write('Avatar', undefined)}>
                  {t('recipeAvatarRemove')}
                </button>
              )}
            </div>
          </div>
          <textarea
            rows={2}
            maxLength={280}
            placeholder={t('recipeDescription')}
            aria-label={t('recipeDescription')}
            value={typeof display.Description === 'string' ? display.Description : ''}
            onChange={(event) => write('Description', event.target.value || undefined)}
          />
          <div className="color-swatches" role="radiogroup" aria-label={t('recipeColor')}>
            {SWATCHES.map((swatch) => (
              <button
                key={swatch}
                type="button"
                role="radio"
                aria-checked={color === swatch}
                aria-label={swatch}
                title={swatch}
                className="color-swatch"
                style={{ '--swatch': swatch } as CSSProperties}
                onClick={() => write('Color', color === swatch ? undefined : swatch)}
              />
            ))}
            <input
              className="color-hex"
              value={hex}
              placeholder="#rrggbb"
              maxLength={7}
              aria-label={t('recipeColor')}
              aria-invalid={hex !== '' && !HEX.test(hex)}
              onChange={(event) => {
                const value = event.target.value.trim().toLowerCase();
                setHex(value);
                if (value === '') write('Color', undefined);
                else if (HEX.test(value)) write('Color', value);
              }}
            />
          </div>
        </div>
      }
    >
      <span className="recipe-avatar large" style={style} aria-hidden="true">
        {picture}
      </span>
    </Menu>
  );
}
