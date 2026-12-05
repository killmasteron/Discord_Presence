import { describe, expect, it } from 'vitest';

import { formatClock, parseClock } from './clock';

describe('reloj', () => {
  it('formatea como Discord', () => {
    expect(formatClock(0)).toBe('0:00');
    expect(formatClock(225)).toBe('3:45');
    expect(formatClock(3723)).toBe('1:02:03');
    expect(formatClock(-5)).toBe('0:00');
  });

  it('lee m:ss, h:mm:ss y segundos', () => {
    expect(parseClock('3:45')).toBe(225);
    expect(parseClock(' 1:02:03 ')).toBe(3723);
    expect(parseClock('90')).toBe(90);
    expect(parseClock('120:00')).toBe(7200);
  });

  it('rechaza lo que no es un reloj', () => {
    for (const bad of ['', '3:75', '1:60:00', 'a:10', '1:2:3:4', '-1', '3.5']) {
      expect(parseClock(bad), bad).toBeNull();
    }
  });
});
