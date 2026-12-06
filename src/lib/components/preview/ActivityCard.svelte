<script lang="ts">
  import ImageIcon from '@lucide/svelte/icons/image';
  import { onMount } from 'svelte';

  import type { ActivityView } from '../../bindings/ActivityView';
  import type { ImageView } from '../../bindings/ImageView';
  import type { UserView } from '../../bindings/UserView';
  import { formatClock } from '../../clock';
  import { thumbnailFor } from '../../presets';
  import { type Key, t } from '../../i18n/index.svelte';

  interface Props {
    activity: ActivityView;
    variant: 'profile' | 'popout';
    theme: 'dark' | 'light';
    user?: UserView | null;
    /** Cargar las imágenes por URL `https://` (Ajustes; D-058). */
    loadImages?: boolean;
  }

  let { activity, variant, theme, user = null, loadImages = false }: Props = $props();

  /** URL que no se pudieron cargar: se vuelve al hueco con el dominio. */
  let failed = $state<string[]>([]);

  /** Qué dibujar para una imagen: el icono propio de un preset incluido o, si el usuario lo
   *  permite, la URL `https://` tal cual. Las claves de asset nunca se descargan (D-015). */
  function sourceFor(image: string): string | null {
    const builtin = thumbnailFor(image);
    if (builtin) return builtin;
    if (!loadImages || !/^https:\/\//i.test(image) || failed.includes(image)) return null;
    return image;
  }

  let now = $state(Date.now());
  onMount(() => {
    const timer = setInterval(() => {
      now = Date.now();
    }, 1000);
    return () => {
      clearInterval(timer);
    };
  });

  const KIND: Record<ActivityView['kind'], Key> = {
    playing: 'editor.kindPlaying',
    listening: 'editor.kindListening',
    watching: 'editor.kindWatching',
    competing: 'editor.kindCompeting',
  };

  function clock(ms: number): string {
    const total = Math.max(0, Math.floor(ms / 1000));
    const h = Math.floor(total / 3600);
    const m = String(Math.floor((total % 3600) / 60)).padStart(2, '0');
    const s = String(total % 60).padStart(2, '0');
    return h > 0 ? `${String(h)}:${m}:${s}` : `${m}:${s}`;
  }

  /** Escuchando o Viendo con inicio y fin: Discord dibuja una barra de progreso. */
  const progress = $derived.by(() => {
    const { start, end } = activity;
    if (start === null || end === null || end <= start) return null;
    if (activity.kind !== 'listening' && activity.kind !== 'watching') return null;
    const total = (end - start) / 1000;
    const elapsed = Math.min(total, Math.max(0, (now - start) / 1000));
    return { elapsed, total };
  });

  const time = $derived.by(() => {
    if (activity.end !== null) return t('editor.previewLeft', { time: clock(activity.end - now) });
    if (activity.start !== null) return t('editor.previewElapsed', { time: clock(now - activity.start) });
    return null;
  });

  const title = $derived(activity.name ?? t('editor.previewAppName'));

  /** Texto de la lista de miembros según `statusDisplay`. */
  const memberLine = $derived.by(() => {
    const shown =
      activity.statusDisplay === 'state'
        ? (activity.state?.text ?? title)
        : activity.statusDisplay === 'details'
          ? (activity.details?.text ?? title)
          : title;
    return `${t(KIND[activity.kind])} ${shown}`;
  });

  /** Pie de la imagen sin cargar: la clave del asset o el dominio de la URL. */
  function caption(image: string): string {
    if (!/^https?:\/\//i.test(image)) return image || '—';
    try {
      return new URL(image).hostname;
    } catch {
      return image;
    }
  }
  const initials = (name: string) => name.trim().slice(0, 1).toUpperCase() || '?';
</script>

{#snippet asset(image: ImageView | null, small: boolean)}
  {#if image}
    {@const src = sourceFor(image.image)}
    <span
      class="asset {small ? 'asset-small' : 'asset-large'}"
      title={image.text ?? undefined}
      aria-label={image.text ?? (small ? t('editor.smallImage') : t('editor.largeImage'))}
      role="img"
    >
      {#if src}
        <img
          class="asset-img"
          {src}
          alt=""
          referrerpolicy="no-referrer"
          onerror={() => {
            failed = [...failed, image.image];
          }}
        />
      {:else}
        <ImageIcon size={small ? 10 : 22} aria-hidden="true" />
        {#if !small}<span class="asset-key">{caption(image.image)}</span>{/if}
      {/if}
    </span>
  {/if}
{/snippet}

<div class="dc dc-{theme} {variant}">
  {#if variant === 'popout'}
    <div class="member">
      <span class="avatar" aria-hidden="true">
        {#if user?.avatarUrl}<img src={user.avatarUrl} alt="" />{:else}{initials(
            user?.displayName ?? t('editor.previewYou'),
          )}{/if}
        <span class="presence-dot"></span>
      </span>
      <div class="min-w-0">
        <p class="member-name">{user?.displayName ?? t('editor.previewYou')}</p>
        <p class="member-line">{memberLine}</p>
      </div>
    </div>
  {:else}
    <p class="header">{t(KIND[activity.kind])}</p>
    <div class="body">
      {#if activity.largeImage}
        <div class="images">
          {@render asset(activity.largeImage, false)}
          {@render asset(activity.smallImage, true)}
        </div>
      {/if}
      <div class="text">
        <p class="name">{title}</p>
        {#if activity.details}<p class="line" class:link={activity.details.url}>
            {activity.details.text}
          </p>{/if}
        {#if activity.state}
          <p class="line" class:link={activity.state.url}>
            {activity.state.text}
            {#if activity.party}{t('editor.previewParty', {
                current: activity.party[0],
                max: activity.party[1],
              })}{/if}
          </p>
        {/if}
        {#if progress}
          <div class="progress">
            <progress
              max={Math.round(progress.total)}
              value={Math.round(progress.elapsed)}
              aria-label={t('editor.previewProgress', {
                elapsed: formatClock(progress.elapsed),
                total: formatClock(progress.total),
              })}
            ></progress>
            <span class="progress-times" aria-hidden="true"
              ><span>{formatClock(progress.elapsed)}</span><span>{formatClock(progress.total)}</span></span
            >
          </div>
        {:else if time}<p class="line time">{time}</p>{/if}
      </div>
    </div>
    {#if activity.buttons.length > 0}
      <div class="buttons">
        {#each activity.buttons as button, i (i)}
          <span class="button" title={button.url}>{button.label}</span>
        {/each}
      </div>
    {/if}
  {/if}
</div>

<style>
  .dc {
    --dc-bg: #232428;
    --dc-card: #111214;
    --dc-ink: #f2f3f5;
    --dc-muted: #b5bac1;
    --dc-button: #4e5058;
    --dc-button-hover: #6d6f78;
    --dc-link: #00a8fc;
    background: var(--dc-bg);
    color: var(--dc-ink);
    border-radius: 10px;
    padding: 12px;
    font-family: 'gg sans', var(--font-sans);
    user-select: none;
  }
  .dc-light {
    --dc-bg: #ffffff;
    --dc-card: #f2f3f5;
    --dc-ink: #060607;
    --dc-muted: #4e5058;
    --dc-button: #e3e5e8;
    --dc-button-hover: #d1d4d9;
    --dc-link: #006ce7;
    box-shadow: inset 0 0 0 1px rgb(0 0 0 / 0.08);
  }
  .header {
    font-size: 12px;
    font-weight: 700;
    color: var(--dc-ink);
    margin-bottom: 8px;
  }
  .body {
    display: flex;
    gap: 12px;
    align-items: center;
  }
  .images {
    position: relative;
    flex-shrink: 0;
  }
  .asset {
    display: grid;
    place-items: center;
    background: var(--dc-card);
    color: var(--dc-muted);
  }
  .asset-large {
    width: 72px;
    height: 72px;
    border-radius: 8px;
    align-content: center;
    gap: 4px;
  }
  .asset-img {
    width: 100%;
    height: 100%;
    border-radius: inherit;
    object-fit: cover;
  }
  .asset-key {
    max-width: 64px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 9px;
  }
  .asset-small {
    position: absolute;
    right: -4px;
    bottom: -4px;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    border: 3px solid var(--dc-bg);
  }
  .text {
    min-width: 0;
    flex: 1;
  }
  .name {
    font-size: 14px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .line {
    font-size: 13px;
    color: var(--dc-muted);
    line-height: 1.35;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .line.link {
    color: var(--dc-link);
  }
  .time {
    font-variant-numeric: tabular-nums;
  }
  .progress {
    margin-top: 6px;
  }
  .progress progress {
    display: block;
    width: 100%;
    height: 4px;
    border: 0;
    border-radius: 2px;
    overflow: hidden;
    appearance: none;
    background: var(--dc-button);
  }
  .progress progress::-webkit-progress-bar {
    background: var(--dc-button);
  }
  .progress progress::-webkit-progress-value {
    background: var(--dc-ink);
    border-radius: 2px;
  }
  .progress progress::-moz-progress-bar {
    background: var(--dc-ink);
  }
  .progress-times {
    display: flex;
    justify-content: space-between;
    margin-top: 4px;
    font-size: 11px;
    color: var(--dc-muted);
    font-variant-numeric: tabular-nums;
  }
  .buttons {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 12px;
  }
  .button {
    display: block;
    text-align: center;
    padding: 6px 12px;
    border-radius: 8px;
    font-size: 14px;
    font-weight: 500;
    background: var(--dc-button);
    color: var(--dc-ink);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .member {
    display: flex;
    gap: 10px;
    align-items: center;
  }
  .avatar {
    position: relative;
    flex-shrink: 0;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border-radius: 50%;
    background: var(--accent-fill);
    color: var(--on-accent);
    font-weight: 700;
    font-size: 14px;
  }
  .avatar img {
    width: 100%;
    height: 100%;
    border-radius: 50%;
  }
  .presence-dot {
    position: absolute;
    right: -2px;
    bottom: -2px;
    width: 12px;
    height: 12px;
    border-radius: 50%;
    background: #23a55a;
    border: 3px solid var(--dc-bg);
  }
  .member-name {
    font-size: 15px;
    font-weight: 500;
    line-height: 1.2;
  }
  .member-line {
    font-size: 12px;
    color: var(--dc-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
