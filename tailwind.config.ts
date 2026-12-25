import type { Config } from 'tailwindcss'

// As CORES e o dark mode vêm da fonte única do design system (@evmach/ui/styles/theme.css, via @theme
// inline + @custom-variant) — NÃO declarar paleta/borderRadius/darkMode aqui.
// Este config (@config no globals.css) mantém só as animações.
const config: Config = {
  content: ['./index.html', './src/**/*.{ts,tsx}'],
  theme: {
    extend: {
      keyframes: {
        'accordion-down': {
          from: { height: '0' },
          to: { height: 'var(--radix-accordion-content-height)' },
        },
        'accordion-up': {
          from: { height: 'var(--radix-accordion-content-height)' },
          to: { height: '0' },
        },
      },
      animation: {
        'accordion-down': 'accordion-down 0.2s ease-out',
        'accordion-up': 'accordion-up 0.2s ease-out',
      },
    },
  },
  plugins: [],
}

export default config
