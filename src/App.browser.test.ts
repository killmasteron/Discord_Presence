import { describe, expect, it } from 'vitest';
import { page, userEvent } from 'vitest/browser';

import { axeViolations, mountApp, sleep } from './test/harness';
import { ui, type View, VIEWS } from './lib/stores/ui.svelte';
import { app } from './lib/stores/app.svelte';

const NAV: Record<View, string> = {
  library: 'Biblioteca',
  editor: 'Editor',
  automation: 'Automatización',
  settings: 'Ajustes',
  security: 'Seguridad',
};

describe('accesibilidad (axe, WCAG 2.1 AA)', () => {
  for (const theme of ['dark', 'light'] as const) {
    it(`todas las vistas en tema ${theme === 'dark' ? 'oscuro' : 'claro'}`, async () => {
      await mountApp({
        config: { theme, rotation: { enabled: true, presets: [], intervalSecs: 300, order: 'random' } },
      });
      const failures: string[] = [];
      for (const view of VIEWS) {
        if (view === 'editor') ui.selectedId = app.presets[0]?.id ?? null;
        await page.getByRole('navigation').getByRole('button', { name: NAV[view] }).click();
        await sleep(view === 'editor' ? 400 : 60);
        failures.push(...(await axeViolations()).map((v) => `${view}: ${v}`));
      }
      // Diálogos: paleta, asistente del Application ID y confirmación.
      ui.paletteOpen = true;
      await sleep(60);
      failures.push(...(await axeViolations()).map((v) => `palette: ${v}`));
      ui.paletteOpen = false;
      ui.wizardOpen = true;
      await sleep(60);
      failures.push(...(await axeViolations()).map((v) => `wizard: ${v}`));
      ui.wizardOpen = false;
      void ui.confirm({ title: 'Título', body: 'Cuerpo', confirmLabel: 'Aceptar', danger: true });
      await sleep(60);
      failures.push(...(await axeViolations()).map((v) => `confirm: ${v}`));
      ui.answer(false);
      expect(failures).toEqual([]);
    });
  }

  it('el onboarding también', async () => {
    await mountApp({ config: { onboardingDone: false } });
    await expect.element(page.getByRole('dialog')).toBeVisible();
    expect(await axeViolations()).toEqual([]);
  });
});

describe('biblioteca', () => {
  it('busca sin tildes ni mayúsculas', async () => {
    await mountApp();
    await page.getByPlaceholder('Buscar por nombre o etiqueta').fill('leonida');
    await expect.element(page.getByRole('heading', { name: 'GTA VI' })).toBeVisible();
    await expect.element(page.getByRole('heading', { name: 'Claude Code' })).not.toBeInTheDocument();
  });

  it('activar marca la tarjeta como activa', async () => {
    const { backend } = await mountApp();
    await page.getByRole('listitem', { name: 'X' }).getByRole('button', { name: 'Activar' }).click();
    await expect
      .element(page.getByRole('listitem', { name: 'X' }).getByRole('button', { name: 'Activo' }))
      .toBeDisabled();
    expect(backend.calls.some((c) => c.command === 'activate' && c.args?.['id'] === 'p_mock_x')).toBe(true);
  });

  it('eliminar ofrece deshacer y lo deshace', async () => {
    await mountApp();
    await page.getByRole('listitem', { name: 'GTA VI' }).getByRole('button', { name: 'Eliminar' }).click();
    await expect.element(page.getByRole('heading', { name: 'GTA VI' })).not.toBeInTheDocument();
    await page.getByRole('button', { name: 'Deshacer' }).first().click();
    await expect.element(page.getByRole('heading', { name: 'GTA VI' })).toBeVisible();
  });

  it('Alt+↓ reordena desde el teclado', async () => {
    const { backend } = await mountApp();
    (page.getByRole('listitem', { name: 'Claude Code' }).element() as HTMLElement).focus();
    await userEvent.keyboard('{Alt>}{ArrowDown}{/Alt}');
    await expect.poll(() => app.presets.map((p) => p.title)).toEqual(['GTA VI', 'Claude Code', 'X']);
    expect(backend.calls.filter((c) => c.command === 'preset_reorder')).toHaveLength(1);
    expect(document.activeElement?.getAttribute('aria-label')).toBe('Claude Code');
  });
});

describe('editor', () => {
  async function openEditor() {
    const mounted = await mountApp();
    await page.getByRole('listitem', { name: 'Claude Code' }).getByRole('button', { name: 'Editar' }).click();
    await expect.element(page.getByRole('heading', { level: 1, name: 'Claude Code' })).toBeVisible();
    return mounted;
  }

  it('valida en vivo y bloquea el envío con errores', async () => {
    await openEditor();
    await page.getByLabelText('Segunda línea', { exact: true }).fill('x');
    await expect.element(page.getByText('Demasiado corto: mínimo 2 caracteres')).toBeVisible();
    await expect.element(page.getByText('Problemas que impiden enviarlo: 1')).toBeVisible();
    await expect
      .element(page.getByLabelText('Segunda línea', { exact: true }))
      .toHaveAttribute('aria-invalid', 'true');
  });

  it('avisa de variables desconocidas', async () => {
    await openEditor();
    await page.getByLabelText('Primera línea', { exact: true }).fill('Hola {nada}');
    await expect.element(page.getByText('Variable desconocida: nada')).toBeVisible();
  });

  it('autoguarda agrupando las ediciones del mismo campo', async () => {
    const { backend } = await openEditor();
    const details = page.getByLabelText('Primera línea', { exact: true });
    await details.fill('Uno');
    await details.fill('Uno dos');
    await details.fill('Uno dos tres');
    // Según el ritmo, el guardado diferido puede salir en una o más llamadas; lo que
    // agrupa el historial es la clave de edición, la misma en todas.
    const updates = () => backend.calls.filter((c) => c.command === 'preset_update');
    await expect
      .poll(() => app.preset('p_mock_claude-code')?.activity.details.value, { timeout: 2000 })
      .toBe('Uno dos tres');
    expect(updates().length).toBeGreaterThan(0);
    expect(updates().every((c) => c.args?.['editKey'] === 'details')).toBe(true);
    const before = updates().length;
    await page.getByLabelText('Segunda línea', { exact: true }).fill('Otra cosa');
    await expect.poll(() => updates().length, { timeout: 2000 }).toBeGreaterThan(before);
    expect(updates().at(-1)?.args?.['editKey']).toBe('state');
  });

  it('«Reproduciendo» guarda duración y posición y dibuja la barra con «Escuchando»', async () => {
    await openEditor();
    await page.getByLabelText('Mostrar', { exact: true }).selectOptions('progress');
    const duration = page.getByLabelText('Duración total');
    await duration.fill('4:00');
    await userEvent.tab();
    await page.getByLabelText('Empieza en').fill('1:30');
    await userEvent.tab();
    await expect
      .poll(() => app.preset('p_mock_claude-code')?.activity.time, { timeout: 2000 })
      .toEqual({ kind: 'progress', seconds: 240, positionSecs: 90, repeat: true });

    // Un valor que no es un reloj no cambia nada y el campo vuelve a mostrar el anterior.
    await duration.fill('abc');
    await userEvent.tab();
    await expect.element(duration).toHaveValue('4:00');

    await page.getByRole('button', { name: 'Usar «Escuchando»' }).click();
    await expect
      .poll(() => app.preset('p_mock_claude-code')?.activity.kind, { timeout: 2000 })
      .toBe('listening');
    await expect.element(page.getByRole('button', { name: 'Usar «Escuchando»' })).not.toBeInTheDocument();
    await expect.element(page.getByRole('progressbar').first()).toBeVisible();
  });

  it('como mucho dos botones', async () => {
    await openEditor();
    await page.getByRole('button', { name: 'Añadir botón' }).click();
    await page.getByRole('button', { name: 'Añadir botón' }).click();
    await expect.element(page.getByText('Discord admite como máximo 2 botones.')).toBeVisible();
    await expect.element(page.getByRole('button', { name: 'Añadir botón' })).not.toBeInTheDocument();
  });

  it('Ctrl+Z fuera de un campo deshace el último cambio guardado', async () => {
    await openEditor();
    await page.getByLabelText('Nombre en la biblioteca').fill('Renombrado');
    await expect.poll(() => app.preset('p_mock_claude-code')?.title, { timeout: 2000 }).toBe('Renombrado');
    (document.activeElement as HTMLElement | null)?.blur();
    await userEvent.keyboard('{Control>}z{/Control}');
    await expect.poll(() => app.preset('p_mock_claude-code')?.title).toBe('Claude Code');
    await expect.element(page.getByLabelText('Nombre en la biblioteca')).toHaveValue('Claude Code');
  });

  it('sin nombre guarda el resto con el nombre anterior', async () => {
    const { backend } = await openEditor();
    await page.getByLabelText('Nombre en la biblioteca').fill('');
    await page.getByLabelText('Primera línea', { exact: true }).fill('Sigue guardándose');
    await expect
      .poll(() => app.preset('p_mock_claude-code')?.activity.details.value, { timeout: 2000 })
      .toBe('Sigue guardándose');
    expect(app.preset('p_mock_claude-code')?.title).toBe('Claude Code');
    expect(backend.calls.filter((c) => c.command === 'preset_update').length).toBeGreaterThan(0);
    await expect.element(page.getByLabelText('Nombre en la biblioteca')).toHaveValue('');
  });

  it('si guardar falla lo dice y reintenta sin perder lo escrito', async () => {
    const { backend } = await openEditor();
    const original = backend.invoke.bind(backend);
    let failing = true;
    backend.invoke = <T>(command: Parameters<typeof original>[0], args?: Record<string, unknown>) =>
      failing && command === 'preset_update'
        ? Promise.reject(new Error('disco lleno'))
        : original<T>(command, args);
    await page.getByLabelText('Primera línea', { exact: true }).fill('No se pierde');
    await expect.element(page.getByRole('alert').filter({ hasText: 'No guardado' })).toBeVisible();
    failing = false;
    await page.getByRole('button', { name: 'Reintentar' }).click();
    await expect.element(page.getByText('Guardado', { exact: true })).toBeVisible();
    expect(app.preset('p_mock_claude-code')?.activity.details.value).toBe('No se pierde');
  });

  it('Ctrl+S con el foco en Etiquetas las guarda', async () => {
    await openEditor();
    await page.getByLabelText('Etiquetas').fill('uno, dos, uno');
    await userEvent.keyboard('{Control>}s{/Control}');
    await expect
      .poll(() => app.preset('p_mock_claude-code')?.tags, { timeout: 2000 })
      .toEqual(['uno', 'dos']);
  });

  it('cambiar de preset con cambios pendientes los guarda en el suyo', async () => {
    await openEditor();
    await page.getByLabelText('Primera línea', { exact: true }).fill('Pendiente');
    ui.edit('p_mock_gta-vi');
    await expect.element(page.getByRole('heading', { level: 1, name: 'GTA VI' })).toBeVisible();
    await expect.poll(() => app.preset('p_mock_claude-code')?.activity.details.value).toBe('Pendiente');
    expect(app.preset('p_mock_gta-vi')?.activity.details.value).toBe('Explorando Leonida');
  });
});

describe('paleta de comandos', () => {
  it('Ctrl+K, filtrar e Intro ejecuta', async () => {
    const { backend } = await mountApp();
    await userEvent.keyboard('{Control>}k{/Control}');
    await expect.element(page.getByRole('combobox')).toHaveFocus();
    await userEvent.keyboard('activar gta');
    await expect.element(page.getByRole('option', { name: 'Activar: GTA VI' })).toBeVisible();
    await userEvent.keyboard('{Enter}');
    await expect.element(page.getByRole('dialog')).not.toBeInTheDocument();
    await expect
      .poll(() => backend.calls.some((c) => c.command === 'activate' && c.args?.['id'] === 'p_mock_gta-vi'))
      .toBe(true);
  });

  it('sin resultados lo dice y las flechas no rompen nada', async () => {
    const { backend } = await mountApp();
    await userEvent.keyboard('{Control>}k{/Control}');
    await userEvent.keyboard('zzzz');
    await expect.element(page.getByText('Nada coincide')).toBeVisible();
    await expect.element(page.getByRole('combobox')).not.toHaveAttribute('aria-activedescendant');
    const before = backend.calls.length;
    await userEvent.keyboard('{ArrowDown}{Enter}');
    expect(backend.calls.length).toBe(before);
  });

  it('Escape la cierra', async () => {
    await mountApp();
    await userEvent.keyboard('{Control>}k{/Control}');
    await expect.element(page.getByRole('dialog')).toBeVisible();
    await userEvent.keyboard('{Escape}');
    await expect.element(page.getByRole('dialog')).not.toBeInTheDocument();
  });
});

describe('onboarding', () => {
  it('pide un Application ID válido y activa el primer preset', async () => {
    const { backend } = await mountApp({ config: { onboardingDone: false } });
    await page.getByRole('button', { name: 'Continuar' }).click();
    const input = page.getByLabelText('Application ID global');
    await input.fill('123');
    await expect.element(page.getByText('Debe tener entre 17 y 20 cifras')).toBeVisible();
    await expect.element(page.getByRole('button', { name: 'Continuar' })).toBeDisabled();
    await input.fill('1234567890123456789');
    await page.getByRole('button', { name: 'Continuar' }).click();
    await page.getByRole('radio', { name: 'GTA VI' }).click();
    await page.getByRole('button', { name: 'Empezar' }).click();
    await expect.element(page.getByRole('dialog')).not.toBeInTheDocument();
    expect(app.config?.appId).toBe('1234567890123456789');
    expect(app.config?.onboardingDone).toBe(true);
    await expect.poll(() => backend.calls.some((c) => c.command === 'activate')).toBe(true);
  });
});

describe('onboarding (2)', () => {
  it('recoge el Application ID que guarda el asistente y Escape no lo cierra', async () => {
    await mountApp({ config: { onboardingDone: false } });
    await userEvent.keyboard('{Escape}');
    await expect.element(page.getByRole('dialog')).toBeVisible();
    await page.getByRole('button', { name: 'Continuar' }).click();
    await page.getByRole('button', { name: 'Ayúdame a conseguirlo' }).click();
    await page.getByLabelText('Pega aquí el Application ID').fill('9876543210987654321');
    await page.getByRole('button', { name: 'Guardar' }).click();
    await expect.element(page.getByLabelText('Application ID global')).toHaveValue('9876543210987654321');
    await expect.element(page.getByRole('button', { name: 'Continuar' })).toBeEnabled();
  });
});

describe('idioma', () => {
  it('sigue a la configuración', async () => {
    await mountApp({ config: { locale: 'en' } });
    await expect.element(page.getByRole('navigation').getByRole('button', { name: 'Library' })).toBeVisible();
    expect(document.documentElement.lang).toBe('en');
  });
});
