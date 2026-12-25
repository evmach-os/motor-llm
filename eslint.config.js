import js from '@eslint/js'
import globals from 'globals'
import reactHooks from 'eslint-plugin-react-hooks'
import reactRefresh from 'eslint-plugin-react-refresh'
import tseslint from 'typescript-eslint'

export default tseslint.config(
  // As pastas Rust (motor, núcleo, app…), os modelos e a saída do build (inclusive a dos pacotes/*/dist) não são do front.
  { ignores: ['**/dist', 'target', 'motor', 'nucleo', 'app', 'protocolo', 'painel', 'xtask', 'portable', 'referencias-modelos', 'ferramentas', 'docker', '.venv-referencia'] },
  {
    extends: [js.configs.recommended, ...tseslint.configs.recommended],
    files: ['**/*.{ts,tsx}'],
    languageOptions: {
      ecmaVersion: 2020,
      globals: globals.browser,
    },
    plugins: {
      'react-hooks': reactHooks,
      'react-refresh': reactRefresh,
    },
    rules: {
      ...reactHooks.configs.recommended.rules,
      'react-refresh/only-export-components': ['warn', { allowConstantExport: true }],
      // Regras novas do React Compiler (eslint-plugin-react-hooks 7.x) ficam como AVISO na
      // convergência (Fase 2) — dívida técnica sinalizada, sem travar o build. Igual a @evmach/eslint-config.
      'react-hooks/set-state-in-effect': 'warn',
      'react-hooks/purity': 'warn',
      'react-hooks/refs': 'warn',
      'react-hooks/incompatible-library': 'warn',
      'react-hooks/exhaustive-deps': 'warn',
      '@typescript-eslint/no-explicit-any': 'error',
      '@typescript-eslint/no-unused-vars': ['error', { argsIgnorePattern: '^_' }],
    },
  },
)
