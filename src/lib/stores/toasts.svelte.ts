import type { ToastLevel } from '../bindings/ToastLevel';

export interface ToastItem {
  id: number;
  level: ToastLevel;
  message: string;
  /** Acción opcional (p. ej. «Deshacer»). */
  action?: { label: string; run: () => void };
}

const DURATION: Record<ToastLevel, number> = { info: 4000, success: 3500, warning: 7000, error: 9000 };
/** Un aviso con acción da tiempo de sobra para llegar a ella (WCAG 2.2.1). */
const ACTION_DURATION = 12_000;

interface Timer {
  handle: ReturnType<typeof setTimeout> | undefined;
  remaining: number;
  started: number;
}

class Toasts {
  items = $state<ToastItem[]>([]);
  #next = 1;
  #timers = new Map<number, Timer>();
  #paused = false;

  push(level: ToastLevel, message: string, action?: ToastItem['action']): number {
    // El mismo mensaje seguido (p. ej. un error que se repite al teclear) no se apila.
    const same = this.items.find((t) => t.level === level && t.message === message && !t.action && !action);
    if (same) {
      this.#schedule(same.id, DURATION[level]);
      return same.id;
    }
    const id = this.#next++;
    const item: ToastItem = action ? { id, level, message, action } : { id, level, message };
    // Como mucho 4 a la vez: el más antiguo sale primero.
    for (const old of this.items.slice(0, -3)) this.#clearTimer(old.id);
    this.items = [...this.items.slice(-3), item];
    this.#schedule(id, action ? ACTION_DURATION : DURATION[level]);
    return id;
  }

  dismiss(id: number): void {
    this.#clearTimer(id);
    this.items = this.items.filter((t) => t.id !== id);
  }

  clear(): void {
    for (const id of [...this.#timers.keys()]) this.#clearTimer(id);
    this.items = [];
  }

  /** Con el puntero o el foco encima, los avisos no se van. */
  pause(): void {
    if (this.#paused) return;
    this.#paused = true;
    const now = Date.now();
    for (const timer of this.#timers.values()) {
      clearTimeout(timer.handle);
      timer.handle = undefined;
      timer.remaining = Math.max(0, timer.remaining - (now - timer.started));
    }
  }

  resume(): void {
    if (!this.#paused) return;
    this.#paused = false;
    for (const [id, timer] of this.#timers) this.#schedule(id, Math.max(timer.remaining, 1500));
  }

  #schedule(id: number, ms: number): void {
    const existing = this.#timers.get(id);
    clearTimeout(existing?.handle);
    const timer: Timer = { handle: undefined, remaining: ms, started: Date.now() };
    if (!this.#paused) {
      timer.handle = setTimeout(() => {
        this.dismiss(id);
      }, ms);
    }
    this.#timers.set(id, timer);
  }

  #clearTimer(id: number): void {
    clearTimeout(this.#timers.get(id)?.handle);
    this.#timers.delete(id);
  }
}

export const toasts = new Toasts();
