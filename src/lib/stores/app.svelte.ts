import { api, errorMessage } from '../api';
import type { AppInfo } from '../bindings/AppInfo';
import type { Config } from '../bindings/Config';
import type { PresetView } from '../bindings/PresetView';
import type { Snapshot } from '../bindings/Snapshot';
import type { StatusView } from '../bindings/StatusView';
import { i18n, type Key, type Lang, t } from '../i18n/index.svelte';
import { toasts } from './toasts.svelte';

/** Estado espejo del núcleo: se rellena con `get_snapshot` y se mantiene con eventos. */
class AppStore {
  snapshot = $state<Snapshot | null>(null);
  info = $state<AppInfo | null>(null);
  loadError = $state<string | null>(null);

  get ready(): boolean {
    return this.snapshot !== null;
  }
  get config(): Config | null {
    return this.snapshot?.config ?? null;
  }
  get presets(): PresetView[] {
    return this.snapshot?.presets ?? [];
  }
  get status(): StatusView | null {
    return this.snapshot?.status ?? null;
  }

  preset(id: string | null | undefined): PresetView | undefined {
    return id ? this.presets.find((p) => p.id === id) : undefined;
  }

  /** Preset que se está mostrando ahora (si lo hay). */
  get activeId(): string | null {
    return this.status?.effective?.id ?? null;
  }

  /** ¿Está rotando? La rotación solo actúa en modo automático (D-059). */
  get rotating(): boolean {
    return this.config?.rotation.enabled === true && this.snapshot?.state.mode === 'automatic';
  }

  /**
   * Inicia o detiene la rotación. Iniciarla pasa a automático, porque en manual no rota
   * (D-059); detenerla vuelve a manual si no quedan horarios ni reglas por proceso. Da
   * `'empty'` si no hay presets en la lista (la rotación queda activada, sin modo nuevo).
   */
  async setRotation(on: boolean): Promise<'ok' | 'empty' | 'error'> {
    const config = this.config;
    if (!config) return 'error';
    if (!(await this.updateConfig({ rotation: { ...config.rotation, enabled: on } }))) return 'error';
    const mode = this.snapshot?.state.mode;
    if (on) {
      if (!config.rotation.presets.some((id) => this.preset(id))) return 'empty';
      if (mode !== 'automatic' && !(await attempt(() => api.setMode('automatic')))) return 'error';
    } else {
      const rules = [...config.schedules, ...config.processRules].some((r) => r.enabled);
      if (mode === 'automatic' && !rules && !(await attempt(() => api.setMode('manual')))) {
        return 'error';
      }
    }
    return 'ok';
  }

  #unlisten: (() => void)[] = [];

  async init(): Promise<void> {
    try {
      this.#unlisten = await Promise.all([
        api.onSnapshot((s) => {
          this.snapshot = s;
        }),
        api.onStatus((s) => {
          if (this.snapshot) this.snapshot.status = s;
        }),
        api.onToast((toast) => {
          toasts.push(toast.level, toastText(toast.code, toast.message));
        }),
      ]);
      const [snapshot, info] = await Promise.all([api.snapshot(), api.appInfo()]);
      this.info = info;
      this.snapshot = snapshot;
    } catch (error) {
      this.loadError = errorMessage(error);
    }
  }

  dispose(): void {
    for (const off of this.#unlisten) off();
    this.#unlisten = [];
  }

  /** Idioma efectivo de la UI. */
  get lang(): Lang {
    const locale = this.config?.locale ?? 'system';
    if (locale !== 'system') return locale;
    return (this.info?.systemLang ?? 'es').toLowerCase().startsWith('es') ? 'es' : 'en';
  }

  /** Cambia la configuración (fusiona `patch`) y avisa de los errores. */
  async updateConfig(patch: Partial<Config>): Promise<boolean> {
    const current = this.config;
    if (!current) return false;
    // `patch` puede traer objetos reactivos (proxies): se pasan a datos planos.
    const next: Config = $state.snapshot({ ...current, ...patch });
    // Respuesta optimista: la UI no espera al disco.
    if (this.snapshot) this.snapshot.config = next;
    const notices = await request(() => api.configUpdate(next));
    // Si falló o el núcleo ajustó algo, puede no llegar instantánea: se pide para que la UI
    // no se quede mostrando un valor que no se guardó.
    if (notices === undefined || notices.length > 0) {
      for (const notice of notices ?? []) toasts.push('warning', toastText('configAdjusted', notice));
      try {
        this.snapshot = await api.snapshot();
      } catch {
        // El error ya se mostró.
      }
    }
    return notices !== undefined;
  }
}

/** Ejecuta una acción del núcleo; si falla, muestra el error como aviso y da `undefined`. */
export async function request<T>(action: () => Promise<T>): Promise<T | undefined> {
  try {
    return await action();
  } catch (error) {
    toasts.push('error', t('toasts.error', { message: errorMessage(error) }));
    return undefined;
  }
}

/** Como `request`, pero solo dice si salió bien. */
export async function attempt(action: () => Promise<unknown>): Promise<boolean> {
  let ok = false;
  await request(async () => {
    await action();
    ok = true;
  });
  return ok;
}

export const app = new AppStore();

/**
 * Los avisos del núcleo llegan en español y con más detalle; en otro idioma se usa el
 * texto traducido de su código si se conoce.
 */
export function toastText(code: string | null, message: string): string {
  if (!code || i18n.lang === 'es') return message;
  const key = `toasts.${code}` as Key;
  const text = t(key);
  return text === key ? message : text;
}
