import js from '@eslint/js'
import globals from 'globals'
import reactHooks from 'eslint-plugin-react-hooks'
import reactRefresh from 'eslint-plugin-react-refresh'
import tseslint from 'typescript-eslint'
import { defineConfig } from 'eslint/config'

// Config base compartilhada da plataforma EvMach. Os apps fazem:
//   import evmach from '@evmach/eslint-config'
//   export default defineConfig([globalIgnores(['dist']), ...evmach, /* ajustes do app */])
export default defineConfig([
  {
    files: ['**/*.{ts,tsx}'],
    extends: [
      js.configs.recommended,
      tseslint.configs.recommended,
      reactHooks.configs.flat.recommended,
      reactRefresh.configs.vite,
    ],
    languageOptions: {
      ecmaVersion: 2020,
      globals: globals.browser,
    },
    rules: {
      // shadcn/ui exporta componentes + variantes/constantes no mesmo arquivo (padrão oficial).
      'react-refresh/only-export-components': ['warn', { allowConstantExport: true }],
      // Regras novas, orientadas ao React Compiler, que vieram em eslint-plugin-react-hooks 7.x.
      // Na convergência (Fase 2) ficam como AVISO — sinalizam dívida técnica sem travar o build.
      // Endereçar pontualmente em fase posterior (refactor de effects/refs).
      'react-hooks/set-state-in-effect': 'warn',
      'react-hooks/purity': 'warn',
      'react-hooks/refs': 'warn',
      'react-hooks/incompatible-library': 'warn',
      'react-hooks/exhaustive-deps': 'warn',
    },
  },
])
