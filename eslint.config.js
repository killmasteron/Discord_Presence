import js from '@eslint/js';
import { defineConfig } from 'eslint/config';
import prettier from 'eslint-config-prettier';
import svelte from 'eslint-plugin-svelte';
import globals from 'globals';
import ts from 'typescript-eslint';

import svelteConfig from './svelte.config.js';

export default defineConfig(
  {
    ignores: [
      'dist/',
      'target/',
      'node_modules/',
      'src-tauri/gen/',
      'src-tauri/target/',
      'coverage/',
      'src/lib/bindings/',
    ],
  },
  js.configs.recommended,
  ...ts.configs.strictTypeChecked,
  ...svelte.configs.recommended,
  prettier,
  ...svelte.configs.prettier,
  {
    languageOptions: {
      globals: { ...globals.browser, ...globals.node },
      parserOptions: {
        projectService: true,
        tsconfigRootDir: import.meta.dirname,
        extraFileExtensions: ['.svelte'],
      },
    },
  },
  {
    files: ['**/*.svelte', '**/*.svelte.ts'],
    languageOptions: {
      parserOptions: {
        parser: ts.parser,
        svelteConfig,
      },
    },
  },
  {
    rules: {
      // Seguridad: nunca HTML sin escapar (los textos vienen del usuario).
      'svelte/no-at-html-tags': 'error',
      'no-restricted-globals': [
        'error',
        { name: 'localStorage', message: 'Los datos viven en el store de Rust.' },
        { name: 'sessionStorage', message: 'Los datos viven en el store de Rust.' },
        { name: 'fetch', message: 'La UI no hace peticiones de red.' },
      ],
      'no-console': ['error', { allow: ['warn', 'error'] }],
      eqeqeq: ['error', 'always', { null: 'ignore' }],
    },
  },
  {
    // Herramientas de Node en JS puro: sin reglas que requieren información de tipos.
    files: ['tools/**/*.mjs'],
    extends: [ts.configs.disableTypeChecked],
    languageOptions: { parserOptions: { projectService: false } },
    rules: {
      'no-console': 'off',
      'no-restricted-globals': 'off',
    },
  },
);
