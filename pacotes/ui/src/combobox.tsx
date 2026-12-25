// Seleção de UMA opção com BUSCA — a lista é fechada e o valor é sempre um dos `options`.
//
// Diferença para o `SelectField`: aquele mostra a lista inteira e serve para 3–20 opções fixas; este
// tem campo de busca e serve quando a lista é grande ou vem do servidor. Diferença para o
// `AutocompleteField`: lá o texto digitado É o valor (lista aberta); aqui o texto é só o meio de
// achar, e o que sai no `onChange` é o `value` da opção.
//
// A busca **não** é debounçada aqui dentro: efeito colateral em `useMemo` roda quando o React quiser,
// inclusive duas vezes em StrictMode. Quem busca controla `search`/`onSearchChange` e
// aplica o próprio debounce; omitindo os dois, a filtragem é local (cmdk) e não há busca nenhuma.
import * as React from 'react'
import { ChevronsUpDown, Loader2 } from 'lucide-react'

import { cn } from './cn'
import { Button } from './primitives/button'
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from './primitives/command'
import { Popover, PopoverContent, PopoverTrigger } from './primitives/popover'

export interface ComboboxOption {
  value: string
  label: string
  /** Linha secundária (código, documento, contexto). Entra na busca local. */
  hint?: string
}

export interface ComboboxProps {
  value?: string
  onChange: (value: string) => void
  options: ComboboxOption[]
  /**
   * Termo de busca controlado. Passando `search` + `onSearchChange`, a filtragem é de quem consome
   * (tipicamente o servidor) e o componente NÃO filtra por conta própria — senão filtraria de novo o
   * que já veio filtrado e sumiria com resultado legítimo.
   */
  search?: string
  onSearchChange?: (term: string) => void
  /** Rótulo do gatilho quando nada foi escolhido. */
  placeholder?: string
  searchPlaceholder?: string
  emptyMessage?: string
  loading?: boolean
  disabled?: boolean
  className?: string
  contentClassName?: string
  id?: string
  'aria-label'?: string
}

export function Combobox({
  value,
  onChange,
  options,
  search,
  onSearchChange,
  placeholder = 'Selecione…',
  searchPlaceholder = 'Buscar…',
  emptyMessage = 'Nenhum resultado',
  loading = false,
  disabled = false,
  className,
  contentClassName,
  id,
  ...rest
}: ComboboxProps) {
  const [open, setOpen] = React.useState(false)
  const [buscaLocal, setBuscaLocal] = React.useState('')
  const buscaNoServidor = onSearchChange !== undefined
  const termo = buscaNoServidor ? (search ?? '') : buscaLocal

  const escolhida = options.find((opcao) => opcao.value === value)

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button
          id={id}
          type="button"
          variant="outline"
          role="combobox"
          aria-expanded={open}
          aria-label={rest['aria-label']}
          disabled={disabled}
          className={cn('w-full justify-between font-normal', !escolhida && 'text-muted-foreground', className)}
        >
          <span className="truncate">{escolhida?.label ?? placeholder}</span>
          <ChevronsUpDown className="size-4 shrink-0 opacity-50" />
        </Button>
      </PopoverTrigger>
      <PopoverContent
        align="start"
        className={cn('w-[var(--radix-popover-trigger-width)] p-0', contentClassName)}
      >
        <Command shouldFilter={!buscaNoServidor}>
          <CommandInput
            value={termo}
            onValueChange={(proximo) => (buscaNoServidor ? onSearchChange(proximo) : setBuscaLocal(proximo))}
            placeholder={searchPlaceholder}
          />
          <CommandList>
            {loading && options.length === 0 ? (
              <div className="flex items-center gap-2 px-3 py-6 text-sm text-muted-foreground">
                <Loader2 className="size-4 animate-spin" /> Buscando…
              </div>
            ) : (
              <>
                <CommandEmpty>{emptyMessage}</CommandEmpty>
                <CommandGroup>
                  {options.map((opcao) => (
                    <CommandItem
                      key={opcao.value}
                      // O `value` do cmdk é o que a busca LOCAL casa e precisa ser único: juntar o
                      // rótulo, a dica e o valor cobre "achar por código" e evita colisão de rótulos.
                      value={`${opcao.label} ${opcao.hint ?? ''} ${opcao.value}`}
                      data-checked={opcao.value === value}
                      onSelect={() => {
                        onChange(opcao.value)
                        setOpen(false)
                      }}
                    >
                      <span className="flex min-w-0 flex-col">
                        <span className="truncate">{opcao.label}</span>
                        {opcao.hint ? (
                          <span className="truncate text-xs text-muted-foreground">{opcao.hint}</span>
                        ) : null}
                      </span>
                    </CommandItem>
                  ))}
                </CommandGroup>
              </>
            )}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  )
}
