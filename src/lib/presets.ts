import type { ActivityTemplate } from './bindings/ActivityTemplate';
import type { Preset } from './bindings/Preset';
import type { PresetView } from './bindings/PresetView';

/** Carpeta pública de las imágenes de los presets incluidos (igual que `IMAGE_BASE` en
 * `builtin.rs`; un test lo comprueba). */
export const BUILTIN_IMAGE_BASE =
  'https://raw.githubusercontent.com/alexdevsys/Discord_Presence/main/assets/presets/v1/';

const THUMBNAILS = import.meta.glob<string>('./assets/presets/*.png', {
  eager: true,
  import: 'default',
  query: '?url',
});

/** Miniatura local de una imagen de preset incluido (o `null`): así se ve el icono sin
 * descargar nada. */
export function thumbnailFor(image: string): string | null {
  if (!image.startsWith(BUILTIN_IMAGE_BASE)) return null;
  const file = image.slice(BUILTIN_IMAGE_BASE.length);
  return /^[a-z0-9-]+\.png$/.test(file) ? (THUMBNAILS[`./assets/presets/${file}`] ?? null) : null;
}

/** Qué dibujar para una imagen: el icono propio de un preset incluido o, si el usuario lo
 *  permite (D-058), la URL `https://` tal cual. Las claves de asset nunca se descargan
 *  (D-015) y una URL con marcadores `{…}` sin resolver tampoco. */
export function imageSource(image: string, loadImages: boolean): string | null {
  const builtin = thumbnailFor(image);
  if (builtin) return builtin;
  const url = image.trim();
  return loadImages && /^https:\/\/[^\s{}]+$/i.test(url) ? url : null;
}

const off = <T>(value: T) => ({ enabled: false, value });
const on = <T>(value: T) => ({ enabled: true, value });

/** Plantilla vacía (equivale a `ActivityTemplate::default()` del núcleo). */
export function emptyTemplate(): ActivityTemplate {
  return {
    kind: 'playing',
    name: on(''),
    statusDisplay: off('name'),
    details: on(''),
    detailsUrl: off(''),
    state: on(''),
    stateUrl: off(''),
    largeImage: off({ image: '', text: off(''), url: off('') }),
    smallImage: off({ image: '', text: off(''), url: off('') }),
    time: { kind: 'sinceActivation' },
    party: off({ current: 1, max: 4 }),
    buttons: [],
  };
}

/** Preset nuevo; el núcleo le asigna el identificador definitivo. */
export function newPreset(title: string): Preset {
  return {
    id: 'p_new',
    title,
    tags: [],
    favorite: false,
    appId: null,
    builtin: null,
    activity: emptyTemplate(),
  };
}

/** Quita los campos de vista (`builtinStatus`) para devolver un `Preset` al núcleo. */
export function toPreset(view: PresetView): Preset {
  // Mismo orden de campos que el núcleo: el editor compara presets como JSON.
  return {
    id: view.id,
    title: view.title,
    tags: view.tags,
    favorite: view.favorite,
    appId: view.appId,
    builtin: view.builtin,
    activity: view.activity,
  };
}

/** Resumen de una línea para las tarjetas («Nombre · detalles»). */
export function summary(preset: Preset): string {
  const a = preset.activity;
  return [a.name, a.details, a.state]
    .filter((f) => f.enabled && f.value.trim() !== '')
    .map((f) => f.value)
    .join(' · ');
}

/** Normaliza texto para buscar sin tildes ni mayúsculas. */
export function normalize(text: string): string {
  return text
    .normalize('NFD')
    .replace(/\p{Diacritic}/gu, '')
    .toLowerCase();
}

export function matches(preset: Preset, query: string): boolean {
  const words = normalize(query).split(/\s+/).filter(Boolean);
  const haystack = normalize([preset.title, ...preset.tags, summary(preset)].join(' '));
  return words.every((w) => haystack.includes(w));
}
