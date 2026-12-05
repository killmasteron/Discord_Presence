/** Duraciones en formato reloj (`m:ss` o `h:mm:ss`), como las muestra Discord. */

/** Segundos → `m:ss` o `h:mm:ss`. */
export function formatClock(totalSecs: number): string {
  const total = Math.max(0, Math.floor(totalSecs));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = String(total % 60).padStart(2, '0');
  return h > 0 ? `${String(h)}:${String(m).padStart(2, '0')}:${s}` : `${String(m)}:${s}`;
}

/** `m:ss`, `h:mm:ss` o solo segundos → segundos; `null` si no tiene ese formato. */
export function parseClock(text: string): number | null {
  const parts = text.trim().split(':');
  if (parts.length > 3 || parts.some((p) => !/^\d{1,4}$/.test(p))) return null;
  const [a = 0, b = 0, c = 0] = parts.map(Number).reverse();
  if (parts.length >= 2 && a >= 60) return null;
  if (parts.length === 3 && b >= 60) return null;
  return a + b * 60 + c * 3600;
}
