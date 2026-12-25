import { Star } from 'lucide-react'
import { cn } from './cn'

export interface FavoriteToggleProps {
  pressed: boolean
  onPressedChange: (pressed: boolean) => void
  /** Rótulo acessível (aria-label). Default: "Favoritar". */
  label?: string
  className?: string
}

/**
 * Botão de favoritar (estrela) genérico e apresentacional. Ativo = estrela preenchida com o
 * primário do tema. Usa `aria-pressed` para leitores de tela.
 */
export function FavoriteToggle({ pressed, onPressedChange, label = 'Favoritar', className }: FavoriteToggleProps) {
  return (
    <button
      type="button"
      aria-pressed={pressed}
      aria-label={label}
      title={label}
      onClick={() => onPressedChange(!pressed)}
      className={cn(
        'inline-flex size-7 items-center justify-center rounded-md transition-colors',
        'focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-ring',
        pressed ? 'text-primary' : 'text-muted-foreground hover:text-foreground',
        className,
      )}
    >
      <Star className={cn('size-5', pressed && 'fill-current')} aria-hidden />
    </button>
  )
}
