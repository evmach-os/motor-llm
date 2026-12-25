// Controle de faixa (volume, sensibilidade, percentual).
//
// ⭐ É o `<input type="range">` NATIVO estilizado com os tokens do tema, e não um slider de
// biblioteca. Dois motivos, nesta ordem: o nativo já traz teclado (setas, Home/End, PageUp/Down),
// `aria-valuenow` e o gesto de arrastar do sistema — reimplementar isso com `div` + `onPointerMove`
// é como um controle deixa de funcionar para quem navega por teclado sem ninguém perceber; e ele não
// custa dependência nova no catálogo.
//
// ⚠️ O estilo mora todo aqui porque trilho e marcador só existem como pseudo-elemento
// (`::-webkit-slider-thumb`, `::-moz-range-thumb`), que nenhuma classe utilitária alcança sem
// variante arbitrária. Escrito à mão em cada tela, cada volume da plataforma teria uma bolinha
// diferente.
import { forwardRef, type InputHTMLAttributes } from 'react'
import { cn } from '../cn'

export interface SliderProps
  extends Omit<InputHTMLAttributes<HTMLInputElement>, 'type' | 'value' | 'onChange'> {
  value: number
  /** Recebe o número já convertido — `event.target.value` de um range é string. */
  onChange: (value: number) => void
}

export const Slider = forwardRef<HTMLInputElement, SliderProps>(function Slider(
  { className, value, onChange, min = 0, max = 100, step = 1, ...resto },
  ref,
) {
  return (
    <input
      ref={ref}
      type="range"
      value={value}
      min={min}
      max={max}
      step={step}
      onChange={(e) => onChange(Number(e.target.value))}
      className={cn(
        'h-6 w-full cursor-pointer appearance-none bg-transparent',
        'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background',
        'disabled:cursor-not-allowed disabled:opacity-50',
        // trilho
        '[&::-webkit-slider-runnable-track]:h-1.5 [&::-webkit-slider-runnable-track]:rounded-full [&::-webkit-slider-runnable-track]:bg-muted',
        '[&::-moz-range-track]:h-1.5 [&::-moz-range-track]:rounded-full [&::-moz-range-track]:bg-muted',
        // marcador (o `-mt` centra o círculo no trilho de 6px)
        '[&::-webkit-slider-thumb]:-mt-[5px] [&::-webkit-slider-thumb]:h-4 [&::-webkit-slider-thumb]:w-4',
        '[&::-webkit-slider-thumb]:appearance-none [&::-webkit-slider-thumb]:rounded-full',
        '[&::-webkit-slider-thumb]:border-2 [&::-webkit-slider-thumb]:border-background [&::-webkit-slider-thumb]:bg-primary',
        '[&::-moz-range-thumb]:h-4 [&::-moz-range-thumb]:w-4 [&::-moz-range-thumb]:rounded-full',
        '[&::-moz-range-thumb]:border-2 [&::-moz-range-thumb]:border-background [&::-moz-range-thumb]:bg-primary',
        className,
      )}
      {...resto}
    />
  )
})
