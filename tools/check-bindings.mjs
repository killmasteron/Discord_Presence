#!/usr/bin/env node
// Comprueba que src/lib/bindings coincide con los tipos de Rust: los regenera en una
// carpeta temporal (ts-rs) y compara archivo a archivo. Para actualizarlos:
//   cargo test -p presenceforge-core --features ts --lib export_bindings
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const committed = 'src/lib/bindings';
const fresh = mkdtempSync(join(tmpdir(), 'pf-bindings-'));
try {
  const { status } = spawnSync(
    'cargo',
    ['test', '-q', '-p', 'presenceforge-core', '--features', 'ts', '--locked', '--lib', 'export_bindings'],
    { stdio: 'inherit', env: { ...process.env, TS_RS_EXPORT_DIR: fresh } },
  );
  if (status !== 0) process.exit(status ?? 1);

  const list = (dir) =>
    readdirSync(dir)
      .filter((f) => f.endsWith('.ts'))
      .sort();
  const a = list(committed);
  const b = list(fresh);
  const problems = [
    ...b.filter((f) => !a.includes(f)).map((f) => `falta ${f}`),
    ...a.filter((f) => !b.includes(f)).map((f) => `sobra ${f}`),
    ...a
      .filter((f) => b.includes(f))
      .filter((f) => readFileSync(join(committed, f), 'utf8') !== readFileSync(join(fresh, f), 'utf8'))
      .map((f) => `desactualizado ${f}`),
  ];
  if (problems.length > 0) {
    console.error(`Bindings TS desactualizados (${String(problems.length)}):\n  ${problems.join('\n  ')}`);
    console.error('Regenera con: cargo test -p presenceforge-core --features ts --lib export_bindings');
    process.exit(1);
  }
  console.log(`Bindings TS al día (${String(a.length)} tipos).`);
} finally {
  rmSync(fresh, { recursive: true, force: true });
}
