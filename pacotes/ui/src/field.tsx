// Campo de formulário: rótulo + controle, com a régua de largura vindo da grade.
//
// ⭐ Por que existe: o desenho já era o mesmo em toda tela de cadastro —
// `<div className="space-y-2"><FieldLabel/><Input/></div>` dentro de um `grid gap-3 md:grid-cols-2` —,
// mas escrito à mão em cada página. Escrito à mão, ele diverge: uma tela põe o rótulo em `text-xs`,
// outra em `text-sm`; uma dá `w-56` ao campo, a vizinha `w-32`; e o formulário fica visivelmente
// torto. Aqui a régua mora uma vez.
//
// 🔴 O caso que originou a promoção (set/2026): havia telas que misturavam
// `Input` (h-10, w-full) com `<select>` nativo (altura do sistema operacional) e `<input
// type="checkbox">` cru, cada um com uma largura improvisada. Reclamado como "cada campo tem seu
// próprio tamanho, parece não seguir a biblioteca" — que era exatamente o que era.
import { Children, cloneElement, isValidElement, useId, type ReactElement, type ReactNode } from 'react'
import { cn } from './cn'
import { Checkbox } from './primitives/checkbox'
import { Label } from './primitives/label'

export interface FieldProps {
  label: ReactNode
  /** Texto pequeno abaixo do controle — motivo, formato esperado, consequência. */
  hint?: ReactNode
  /** Asterisco vermelho antes do rótulo, para campo obrigatório. */
  required?: boolean
  /** Ocupa a linha inteira da grade (`md:col-span-2`) — para e-mail, URL, texto longo. */
  wide?: boolean
  children: ReactNode
  className?: string
}

/**
 * Rótulo + controle, com largura de célula.
 *
 * <p>⚠️ O controle ocupa <b>100% da célula</b>: quem decide a largura é a {@link FieldGrid}, não o
 * campo. É assim que a coluna alinha mesmo com rótulos de tamanhos diferentes — e é por isso que o
 * `w-44` padrão do `SelectField` é anulado aqui.</p>
 *
 * <p>⚠️ O <code>htmlFor</code> sai de graça: quando o filho é UM elemento, ele recebe um
 * <code>id</code> gerado e o rótulo aponta para lá — clicar no texto foca o campo. Com vários filhos
 * (ou um fragmento) não há a quem apontar, e o rótulo fica só como texto.</p>
 */
export function Field({ label, hint, required, wide, children, className }: FieldProps) {
  const gerado = useId()
  const unico =
    Children.count(children) === 1 && isValidElement<{ id?: string }>(children) ? children : null
  const alvo = unico === null ? undefined : (unico.props.id ?? gerado)

  return (
    <div className={cn('min-w-0 space-y-2', wide === true && 'md:col-span-2', className)}>
      <Label htmlFor={alvo}>
        {required === true && (
          <span className="text-destructive" aria-hidden="true">
            *{' '}
          </span>
        )}
        {label}
      </Label>
      {/* `[&>*]:w-full` força o controle a preencher a célula: sem isso o SelectField usa a largura
          padrão dele (`w-44`) e o Input estica, e os dois ficam desalinhados lado a lado. */}
      <div className="min-w-0 [&>*]:w-full">
        {unico === null ? children : cloneElement(unico as ReactElement<{ id?: string }>, { id: alvo })}
      </div>
      {hint !== undefined && <p className="text-xs text-muted-foreground">{hint}</p>}
    </div>
  )
}

/**
 * Grade de campos: `grid gap-3 md:grid-cols-{n}`.
 * ⚠️ `Field` fora de uma `FieldGrid` funciona, mas perde a régua que alinha as colunas.
 */
export function FieldGrid({
  columns = 2,
  children,
  className,
}: {
  columns?: 1 | 2 | 3
  children: ReactNode
  className?: string
}) {
  return (
    <div
      className={cn(
        'grid gap-3',
        columns === 2 && 'md:grid-cols-2',
        columns === 3 && 'md:grid-cols-3',
        className,
      )}
    >
      {children}
    </div>
  )
}

export interface CheckboxFieldProps {
  label: ReactNode
  checked: boolean
  onChange: (checked: boolean) => void
  hint?: ReactNode
  disabled?: boolean
  className?: string
}

/**
 * Caixa de marcar com o rótulo clicável ao lado.
 *
 * ⛔ Sobre o `Checkbox` do design system: <code>&lt;input type="checkbox"&gt;</code> cru ignora o tema
 * e fica com o tamanho do sistema operacional — diferente em cada máquina de cada cliente.
 *
 * ⚠️ Ela mora FORA da `FieldGrid`, em geral: dentro de uma célula ela alinharia pelo topo, na altura do
 * RÓTULO do campo vizinho, e não na do controle.
 */
export function CheckboxField({
  label,
  checked,
  onChange,
  hint,
  disabled,
  className,
}: CheckboxFieldProps) {
  const id = useId()
  return (
    <div className={cn('space-y-1', className)}>
      <div className="flex items-center gap-2">
        <Checkbox
          id={id}
          checked={checked}
          disabled={disabled}
          onCheckedChange={(v) => onChange(v === true)}
        />
        <Label htmlFor={id} className="min-w-0 font-normal">
          {label}
        </Label>
      </div>
      {hint !== undefined && <p className="pl-6 text-xs text-muted-foreground">{hint}</p>}
    </div>
  )
}
