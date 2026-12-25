import { type ReactNode } from 'react'
import { Check } from 'lucide-react'
import { cn } from './cn'
import { FavoriteToggle } from './favorite-toggle'

export interface PlanCompareLine {
  label: string
  value: string
}

export interface PlanCompareCardProps {
  operadora: string
  /**
   * Logotipo da operadora (object URL / `data:`). Quando presente substitui o nome em texto — mesma
   * regra do cabeçalho da cotação impressa. O nome continua no `alt`, então nada se perde sem imagem.
   */
  logoUrl?: string
  /** Subtítulo/slogan da operadora (opcional). */
  operadoraSub?: string
  produto: string
  coparticipacao?: string
  acomodacao?: string
  abrangencia?: string
  /** Texto livre com os atributos do plano ("tabela"). */
  atributos?: string
  /** Detalhamento por faixa (ex.: "0 a 18", "1 × R$ 61,88"). */
  linhas?: PlanCompareLine[]
  /** Total mensal já formatado (ex.: "R$ 296,85"). */
  total: string
  favorito: boolean
  onToggleFavorito: (pressed: boolean) => void
  /** Marca o card com o selo "Melhor preço". */
  melhorPreco?: boolean
  /**
   * Significado da marcação — mesmo card, duas decisões diferentes:
   * `favorito` (estrela) = "entra na cotação que o cliente recebe";
   * `checkbox` = "o cliente FECHOU este plano" (vira uma venda).
   * Usar a mesma estrela nos dois lugares é o caminho curto para o vendedor ignorar as duas.
   */
  selecao?: 'favorito' | 'checkbox'
  /** Card inerte (ex.: plano sem preço, que não pode ser vendido). */
  disabled?: boolean
  /** Slot opcional no rodapé (ex.: botão "usar este plano"). */
  footer?: ReactNode
  className?: string
}

/** Caixa de seleção do modo `checkbox` — mesmo formato da estrela, sem depender do shadcn do app. */
function SelectToggle({
  checked,
  onCheckedChange,
  disabled,
  label = 'Selecionar plano',
}: {
  checked: boolean
  onCheckedChange: (checked: boolean) => void
  disabled?: boolean
  label?: string
}) {
  return (
    <button
      type="button"
      role="checkbox"
      aria-checked={checked}
      aria-label={label}
      title={label}
      disabled={disabled}
      onClick={() => onCheckedChange(!checked)}
      className={cn(
        'inline-flex size-6 items-center justify-center rounded-md border transition-colors',
        'focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-ring',
        checked
          ? 'border-primary bg-primary text-primary-foreground'
          : 'border-border bg-background text-transparent hover:border-primary/60',
        disabled && 'cursor-not-allowed opacity-50',
      )}
    >
      <Check className="size-4" aria-hidden />
    </button>
  )
}

/**
 * Card apresentacional de plano para o comparativo de cotação — só tokens do tema, sem depender
 * do shadcn local do app. A precificação (total/linhas por faixa) vem pronta por prop.
 */
export function PlanCompareCard({
  operadora,
  logoUrl,
  operadoraSub,
  produto,
  coparticipacao,
  acomodacao,
  abrangencia,
  atributos,
  linhas,
  total,
  favorito,
  onToggleFavorito,
  melhorPreco,
  selecao = 'favorito',
  disabled,
  footer,
  className,
}: PlanCompareCardProps) {
  // O card INTEIRO alterna a marcação (o ícone sozinho era um alvo pequeno demais); o ícone continua
  // funcionando e para a propagação para não alternar duas vezes.
  const alternar = () => {
    if (disabled) return
    onToggleFavorito(!favorito)
  }
  const ehCheckbox = selecao === 'checkbox'

  return (
    <div
      role={ehCheckbox ? 'checkbox' : 'button'}
      tabIndex={disabled ? -1 : 0}
      aria-checked={ehCheckbox ? favorito : undefined}
      aria-pressed={ehCheckbox ? undefined : favorito}
      aria-disabled={disabled}
      onClick={alternar}
      onKeyDown={(event) => {
        if (event.key === 'Enter' || event.key === ' ') {
          event.preventDefault()
          alternar()
        }
      }}
      className={cn(
        'flex flex-col gap-2 rounded-xl border bg-card p-3.5 shadow-sm transition-colors',
        'focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring',
        disabled ? 'cursor-not-allowed opacity-60' : 'cursor-pointer',
        favorito ? 'border-primary ring-1 ring-primary/30' : 'border-border',
        !favorito && !disabled && 'hover:border-primary/50',
        className,
      )}
    >
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          {logoUrl ? (
            <img src={logoUrl} alt={operadora} className="h-7 max-w-[140px] object-contain object-left" />
          ) : (
            <p className="truncate text-sm font-extrabold tracking-tight text-foreground">{operadora}</p>
          )}
          {operadoraSub && <p className="truncate text-[10px] font-semibold text-muted-foreground">{operadoraSub}</p>}
        </div>
        <span onClick={(event) => event.stopPropagation()}>
          {ehCheckbox ? (
            <SelectToggle checked={favorito} onCheckedChange={onToggleFavorito} disabled={disabled} />
          ) : (
            <FavoriteToggle pressed={favorito} onPressedChange={onToggleFavorito} />
          )}
        </span>
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <p className="text-sm font-bold text-foreground">{produto}</p>
        {melhorPreco && (
          <span className="rounded-md bg-primary/10 px-2 py-0.5 text-[11px] font-semibold text-primary">
            Melhor preço
          </span>
        )}
      </div>

      <div className="space-y-0.5 text-xs text-muted-foreground">
        {coparticipacao && (
          <p>
            Coparticipação: <span className="font-medium text-foreground">{coparticipacao}</span>
          </p>
        )}
        {(acomodacao || abrangencia) && (
          <p>
            {acomodacao && (
              <>
                Acomodação: <span className="font-medium text-foreground">{acomodacao}</span>
              </>
            )}
            {acomodacao && abrangencia && ' · '}
            {abrangencia && (
              <>
                Abrangência: <span className="font-medium text-foreground">{abrangencia}</span>
              </>
            )}
          </p>
        )}
      </div>

      {atributos && (
        <p className="rounded-md border border-border bg-muted/50 px-2 py-1.5 text-[11px] leading-relaxed text-muted-foreground">
          {atributos}
        </p>
      )}

      {linhas && linhas.length > 0 && (
        <div className="space-y-0.5 border-t border-dashed border-border pt-2">
          {linhas.map((linha) => (
            <div key={linha.label} className="flex justify-between text-xs text-muted-foreground">
              <span>{linha.label}</span>
              <span className="tabular-nums">{linha.value}</span>
            </div>
          ))}
        </div>
      )}

      <div className="flex items-baseline justify-between border-t border-border pt-2">
        <span className="text-xs text-muted-foreground">Total mensal</span>
        <span className="text-base font-bold tabular-nums text-foreground">{total}</span>
      </div>

      {footer}
    </div>
  )
}
