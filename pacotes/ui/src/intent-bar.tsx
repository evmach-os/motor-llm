import { cn } from './cn'

export interface IntentAction {
  label: string
  onClick: () => void
  disabled?: boolean
}

export interface IntentBarProps {
  title?: string
  description?: string
  /** Qual ação recebe o destaque (botão primário). A outra fica com estilo `outline`. */
  emphasis: 'left' | 'right'
  left: IntentAction
  right: IntentAction
  className?: string
}

/**
 * Barra de intenção genérica: dois caminhos sempre disponíveis, com destaque configurável.
 * Ex.: "Enviar cotação (PDF)" × "Efetivar venda" — o tipo de cliente (PF/PJ) define
 * apenas qual é o primário, nunca bloqueia o outro. Estilizada só com tokens do tema.
 */
export function IntentBar({ title, description, emphasis, left, right, className }: IntentBarProps) {
  return (
    <div
      className={cn(
        'flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border bg-muted/40 px-4 py-3',
        className,
      )}
    >
      {(title || description) && (
        <div className="min-w-0 max-w-prose text-sm">
          {title && <p className="font-semibold text-foreground">{title}</p>}
          {description && <p className="text-muted-foreground">{description}</p>}
        </div>
      )}
      <div className="flex flex-wrap gap-2">
        <IntentButton action={left} primary={emphasis === 'left'} />
        <IntentButton action={right} primary={emphasis === 'right'} />
      </div>
    </div>
  )
}

function IntentButton({ action, primary }: { action: IntentAction; primary: boolean }) {
  return (
    <button
      type="button"
      disabled={action.disabled}
      onClick={action.onClick}
      className={cn(
        'inline-flex h-10 items-center justify-center gap-2 rounded-md px-4 text-sm font-semibold transition-colors',
        'focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-ring',
        'disabled:cursor-not-allowed disabled:opacity-50',
        primary
          ? 'bg-primary text-primary-foreground hover:bg-primary/90'
          : 'border border-input bg-background text-foreground hover:bg-muted',
      )}
    >
      {action.label}
    </button>
  )
}
