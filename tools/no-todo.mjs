#!/usr/bin/env node
// Falla si queda algún TODO, FIXME o XXX en el código del producto (regla de PLAN.md).
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { extname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const dirs = ['crates', 'src-tauri/src', 'src-tauri/build.rs', 'src', 'tools', '.github'];
const exts = new Set(['.rs', '.ts', '.js', '.mjs', '.svelte', '.css', '.html', '.json', '.yml', '.toml']);
const skip = new Set(['node_modules', 'target', 'results', 'gen']);
const pattern = /\b(TODO|FIXME|XXX)\b/;
const self = fileURLToPath(import.meta.url);

function* walk(path) {
  const stat = statSync(path, { throwIfNoEntry: false });
  if (!stat) return;
  if (stat.isFile()) {
    if (exts.has(extname(path)) && path !== self) yield path;
    return;
  }
  for (const entry of readdirSync(path)) {
    if (!skip.has(entry)) yield* walk(join(path, entry));
  }
}

const hits = [];
for (const dir of dirs) {
  for (const file of walk(join(root, dir))) {
    readFileSync(file, 'utf8')
      .split('\n')
      .forEach((line, i) => {
        if (pattern.test(line)) hits.push(`${relative(root, file)}:${i + 1}: ${line.trim()}`);
      });
  }
}

if (hits.length > 0) {
  console.error(`Marcadores pendientes (${hits.length}):\n${hits.join('\n')}`);
  process.exitCode = 1;
} else {
  console.log('Sin TODO/FIXME/XXX pendientes.');
}
