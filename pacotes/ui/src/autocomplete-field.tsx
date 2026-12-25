// Campo de texto com SUGESTÃO — o valor é o que está digitado, e a lista só ajuda a chegar nele.
//
// Por que não é o `Combobox`: lá o valor é um id escolhido de uma lista fechada, e o que foi digitado
// é descartado. Aqui o texto É o valor — o filtro "Usuário" do monitoramento aceita id, login, nome
// ou e-mail e quem resolve isso é o servidor, então fechar a lista tiraria funcionalidade. São
// contratos diferentes o bastante para serem dois componentes: um `freeText` booleano faria `value`
// significar duas coisas conforme a prop, que é como uma API vira armadilha.
//
// Por que não é `<datalist>` (que era o que estava na tela): o nativo não tem estilo — o navegador
// desenha a lista com a fonte e a cor DELE, ignorando o design system —, não mostra um segundo campo
// (nome · e-mail) de forma legível, não tem estado de "buscando" e no Windows chega a repetir o valor
// como rótulo. É funcional e feio, nessa ordem.
//
// Teclado (padrão ARIA 1.2 "combobox with list autocomplete"): ↓/↑ navegam, Enter escolhe o item sob o
// cursor, Esc fecha SEM apagar o que foi digitado, Tab sai e mantém o texto.
import * as React from 'react'
import { Loader2, X } from 'lucide-react'

import { cn } from './cn'
import { Input } from './primitives/input'
import { Popover, PopoverAnchor, PopoverContent } from './primitives/popover'

export interface AutocompleteOption {
  /** Texto que vai para o `onChange` quando a opção é escolhida. */
  value: string
  /** Rótulo principal exibido na lista. Omitido, usa o próprio `value`. */
  label?: string
  /** Linha secundária (e-mail, código, contexto). */
  hint?: string
}

export interface AutocompleteFieldProps {
  /** O texto do campo. É também o termo de busca — quem consome faz a query com ele. */
  value: string
  onChange: (value: string) => void
  /** Sugestões JÁ filtradas (a filtragem é de quem busca — normalmente o servidor). */
  options: AutocompleteOption[]
  placeholder?: string
  /** Mensagem quando não há sugestão para o termo. */
  emptyMessage?: string
  /** Mostra o indicador de busca em vez da mensagem de vazio. */
  loading?: boolean
  disabled?: boolean
  /** Esconde o "×" de limpar. Padrão: o botão aparece quando há valor. */
  hideClear?: boolean
  className?: string
  id?: string
  name?: string
  'aria-label'?: string
}

export function AutocompleteField({
  value,
  onChange,
  options,
  placeholder,
  emptyMessage = 'Nenhuma sugestão',
  loading = false,
  disabled = false,
  hideClear = false,
  className,
  id,
  name,
  ...rest
}: AutocompleteFieldProps) {
  const [open, setOpen] = React.useState(false)
  const [active, setActive] = React.useState(-1)
  const wrapperRef = React.useRef<HTMLDivElement>(null)
  const listRef = React.useRef<HTMLUListElement>(null)
  const reactId = React.useId()
  const listId = `${id ?? reactId}-listbox`
  const optionId = (index: number) => `${listId}-${index}`

  // A lista muda a cada resposta do servidor; o item sob o cursor não pode ficar apontando para um
  // índice que sumiu (Enter escolheria outra coisa, ou nada).
  React.useEffect(() => {
    setActive(-1)
  }, [options])

  React.useEffect(() => {
    if (active < 0) return
    // Os `<li>` das opções são filhos diretos do `<ul>` (os estados "buscando"/"vazio" só existem
    // quando não há opção, e aí `active` é -1), então o índice serve direto.
    listRef.current?.children[active]?.scrollIntoView({ block: 'nearest' })
  }, [active])

  const temLista = options.length > 0 || loading || Boolean(value)

  const escolher = (opcao: AutocompleteOption) => {
    onChange(opcao.value)
    setOpen(false)
    setActive(-1)
  }

  const aoTeclar = (event: React.KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault()
      if (!open) {
        setOpen(true)
        return
      }
      if (options.length === 0) return
      const passo = event.key === 'ArrowDown' ? 1 : -1
      setActive((atual) => {
        const proximo = atual + passo
        if (proximo < 0) return options.length - 1
        if (proximo >= options.length) return 0
        return proximo
      })
      return
    }
    if (event.key === 'Enter' && open && active >= 0 && options[active]) {
      // Só engole o Enter quando ele significa "escolher": com a lista fechada (ou sem item sob o
      // cursor) ele continua submetendo o formulário, que é o que se espera de um campo de texto.
      event.preventDefault()
      escolher(options[active])
      return
    }
    if (event.key === 'Escape' && open) {
      event.preventDefault()
      setOpen(false)
      setActive(-1)
    }
  }

  return (
    <Popover open={open && temLista} onOpenChange={setOpen}>
      <PopoverAnchor asChild>
        <div ref={wrapperRef} className="relative">
          <Input
            id={id}
            name={name}
            role="combobox"
            autoComplete="off"
            aria-expanded={open && temLista}
            aria-controls={listId}
            aria-autocomplete="list"
            aria-activedescendant={active >= 0 ? optionId(active) : undefined}
            aria-label={rest['aria-label']}
            value={value}
            placeholder={placeholder}
            disabled={disabled}
            className={cn(!hideClear && value && 'pr-9', className)}
            onChange={(event) => {
              onChange(event.target.value)
              setOpen(true)
            }}
            onFocus={() => setOpen(true)}
            // Fechar no blur não é redundante com o `onInteractOutside`: quando a lista fica vazia, o
            // popover já está fechado do ponto de vista do Radix, então ele não dispara `onOpenChange`
            // e o `open` daqui continua `true` — aí a próxima resposta do servidor reabriria a lista
            // com o campo já sem foco. Escolher uma opção não passa por aqui (o `mousedown` do item
            // faz `preventDefault`, então o foco nunca sai do input).
            onBlur={(event) => {
              if (!wrapperRef.current?.contains(event.relatedTarget)) setOpen(false)
            }}
            onKeyDown={aoTeclar}
          />
          {!hideClear && value && !disabled ? (
            <button
              type="button"
              aria-label="Limpar"
              className="absolute right-2 top-1/2 inline-flex size-6 -translate-y-1/2 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
              onClick={() => {
                onChange('')
                setOpen(false)
                setActive(-1)
              }}
            >
              <X className="size-4" />
            </button>
          ) : null}
        </div>
      </PopoverAnchor>

      <PopoverContent
        align="start"
        className="w-[var(--radix-popover-trigger-width)] p-1"
        // O foco fica no input o tempo todo: é ele que recebe as teclas e é nele que o usuário digita.
        onOpenAutoFocus={(event) => event.preventDefault()}
        // Clicar no próprio campo não é "clicar fora" — é voltar a digitar.
        onInteractOutside={(event) => {
          if (wrapperRef.current?.contains(event.target as Node)) event.preventDefault()
        }}
      >
        <ul ref={listRef} id={listId} role="listbox" className="max-h-64 overflow-y-auto">
          {loading && options.length === 0 ? (
            <li className="flex items-center gap-2 px-2 py-3 text-sm text-muted-foreground">
              <Loader2 className="size-4 animate-spin" /> Buscando…
            </li>
          ) : options.length === 0 ? (
            <li className="px-2 py-3 text-center text-sm text-muted-foreground">{emptyMessage}</li>
          ) : (
            options.map((opcao, indice) => (
              <li
                key={`${opcao.value}-${indice}`}
                id={optionId(indice)}
                role="option"
                aria-selected={indice === active}
                className="group flex cursor-default select-none flex-col rounded-sm px-2 py-1.5 text-sm aria-selected:bg-accent aria-selected:text-accent-foreground"
                // `mousedown` (e não `click`) porque o clique tira o foco do input antes de chegar aqui.
                onMouseDown={(event) => {
                  event.preventDefault()
                  escolher(opcao)
                }}
                onMouseEnter={() => setActive(indice)}
              >
                <span className="truncate">{opcao.label ?? opcao.value}</span>
                {opcao.hint ? (
                  <span className="truncate text-xs text-muted-foreground group-aria-selected:text-accent-foreground">
                    {opcao.hint}
                  </span>
                ) : null}
              </li>
            ))
          )}
        </ul>
      </PopoverContent>
    </Popover>
  )
}
