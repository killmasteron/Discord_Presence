#!/usr/bin/env node
// Ejecuta localmente las mismas comprobaciones que la CI, en el mismo orden.
// Uso: npm run verify            (todo)
//      npm run verify -- --fast  (sin cobertura, cargo-deny ni cargo-audit)
import { spawnSync } from 'node:child_process';

const fast = process.argv.includes('--fast');

/** npm que se está ejecutando (evita depender del npm global del PATH). */
const npmCli = process.env.npm_execpath;
const npm = (...args) => (npmCli ? [process.execPath, [npmCli, ...args]] : ['npm', args]);

const steps = [
  ['Marcadores pendientes', process.execPath, ['tools/no-todo.mjs']],
  ['Frontend · build', ...npm('run', 'build')],
  ['Rust · fmt', 'cargo', ['fmt', '--all', '--check']],
  ['Rust · clippy', 'cargo', ['clippy', '--workspace', '--all-targets', '--locked', '--', '-D', 'warnings']],
  ['Rust · tests', 'cargo', ['nextest', 'run', '--workspace', '--locked']],
  ...(fast
    ? []
    : [
        [
          'Rust · cobertura del núcleo (≥ 85 % de líneas)',
          'cargo',
          [
            'llvm-cov',
            'nextest',
            '-p',
            'presenceforge-core',
            '--locked',
            '--fail-under-lines',
            '85',
            '--summary-only',
          ],
        ],
        ['Rust · deny', 'cargo', ['deny', '--locked', 'check']],
        ['Rust · audit', 'cargo', ['audit', '--deny', 'warnings']],
      ]),
  ['Bindings TS al día', process.execPath, ['tools/check-bindings.mjs']],
  ['Frontend · svelte-check', ...npm('run', 'check')],
  ['Frontend · lint', ...npm('run', 'lint')],
  ['Frontend · formato', ...npm('run', 'format:check')],
  ['Frontend · tests', ...npm('run', 'test')],
];

const results = [];
for (const [name, cmd, args] of steps) {
  console.log(`\n▶ ${name}`);
  const started = Date.now();
  const { status, error } = spawnSync(cmd, args, { stdio: 'inherit', shell: false });
  const ok = status === 0 && !error;
  results.push({ name, ok, seconds: ((Date.now() - started) / 1000).toFixed(1) });
  if (error) console.error(`  No se pudo ejecutar ${cmd}: ${error.message}`);
  if (!ok) break;
}

console.log('\nResumen');
for (const r of results) console.log(`  ${r.ok ? '✔' : '✘'} ${r.name} (${r.seconds} s)`);
const failed = results.some((r) => !r.ok) || results.length < steps.length;
if (failed) {
  console.error('\nverify: FALLÓ');
  process.exitCode = 1;
} else {
  console.log('\nverify: todo en verde');
}
