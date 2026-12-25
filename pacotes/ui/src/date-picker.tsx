import * as Popover from '@radix-ui/react-popover'
import {
  addDays,
  addMonths,
  addYears,
  format,
  getISOWeek,
  isSameDay,
  isSameMonth,
  isValid,
  parse,
  startOfISOWeek,
  startOfMonth,
} from 'date-fns'
import { CalendarDays, ChevronLeft, ChevronRight } from 'lucide-react'
import { useState, type ComponentProps, type ReactNode, type Ref } from 'react'

import { cn } from './cn'
import { usePortalContainer } from './primitives/portal-container'

/** O portal do calendário, no contêiner do contexto (ver `portal-container` — tela cheia). */
function PortalNoContainer({ children }: { children: ReactNode }) {
  return <Popover.Portal container={usePortalContainer()}>{children}</Popover.Portal>
}

export type DatePickerMode = 'date' | 'month' | 'week' | 'datetime'

export type DatePickerProps = Omit<
  ComponentProps<'input'>,
  'type' | 'value' | 'defaultValue' | 'onChange'
> & {
  /** default 'date' */
  mode?: DatePickerMode
  /** Valor no formato do contrato: `yyyy-MM-dd` · `yyyy-MM` · `yyyy-Www` · `yyyy-MM-ddTHH:mm`. */
  value: string
  /** Só dispara com valor COMPLETO e válido (ou `''` ao limpar) — nunca com digitação parcial. */
  onValueChange: (value: string) => void
  /** rótulo sr-only do botão de calendário. default 'Abrir seletor de data' */
  pickerLabel?: string
  ref?: Ref<HTMLInputElement>
}

const INPUT_CLASS =
  'flex h-10 w-full rounded-md border border-input bg-background px-3 py-2 pr-10 text-base shadow-sm transition-colors placeholder:text-muted-foreground focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-50 md:text-sm'

const CELL = 'flex size-8 items-center justify-center rounded-md text-sm transition-colors'

const WEEKDAYS = ['S', 'T', 'Q', 'Q', 'S', 'S', 'D']
const WEEKDAY_NAMES = ['segunda', 'terça', 'quarta', 'quinta', 'sexta', 'sábado', 'domingo']

const TODAY_LABEL: Record<DatePickerMode, string> = {
  date: 'Hoje',
  datetime: 'Agora',
  month: 'Este mês',
  week: 'Esta semana',
}

// Máscara por modo: quantidade de dígitos e o separador que precede cada posição.
const MASK: Record<DatePickerMode, { size: number; sep: Record<number, string>; hint: string }> = {
  date: { size: 8, sep: { 2: '/', 4: '/' }, hint: 'dd/mm/aaaa' },
  month: { size: 6, sep: { 2: '/' }, hint: 'mm/aaaa' },
  datetime: { size: 12, sep: { 2: '/', 4: '/', 8: ' ', 10: ':' }, hint: 'dd/mm/aaaa hh:mm' },
  week: { size: 0, sep: {}, hint: 'Selecione a semana' },
}

const monthLong = new Intl.DateTimeFormat('pt-BR', { month: 'long' })
const monthShort = new Intl.DateTimeFormat('pt-BR', { month: 'short' })
const dayMonth = new Intl.DateTimeFormat('pt-BR', { day: '2-digit', month: '2-digit' })

const pad = (value: number) => String(value).padStart(2, '0')

/** Nome do mês sem o ponto abreviativo do pt-BR ("ago." -> "ago"). */
const shortMonthName = (date: Date) => monthShort.format(date).replace('.', '')

function applyMask(digits: string, mode: DatePickerMode) {
  const { sep } = MASK[mode]
  return digits
    .split('')
    .map((digit, index) => (sep[index] ?? '') + digit)
    .join('')
}

/**
 * Data -> valor do contrato. A semana usa `RRRR-'W'II` (ano ISO + semana ISO): é o mesmo
 * `yyyy-Www` do `input[type=week]` e do back-end, inclusive na virada de ano
 * (01/01/2027 é a semana 53 de 2026).
 */
function toValue(mode: DatePickerMode, date: Date, time: string): string {
  if (mode === 'week') {
    return format(date, "RRRR-'W'II")
  }

  const ymd = `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`
  if (mode === 'month') return ymd.slice(0, 7)
  if (mode === 'datetime') return `${ymd}T${time}`
  return ymd
}

/** Valor do contrato -> data (segunda-feira, no modo semana). `null` se não bater o formato. */
function toDate(mode: DatePickerMode, value: string): Date | null {
  if (!value) {
    return null
  }

  if (mode === 'week') {
    const parsed = parse(value, "RRRR-'W'II", new Date())
    return isValid(parsed) ? startOfISOWeek(parsed) : null
  }

  const match = /^(\d{4})-(\d{2})(?:-(\d{2}))?(?:T(\d{2}):(\d{2}))?/.exec(value)
  if (!match) {
    return null
  }

  const [year, month, day = '01', hour = '00', minute = '00'] = match.slice(1)
  const date = new Date(Number(year), Number(month) - 1, Number(day), Number(hour), Number(minute))
  // Rejeita 31/02 e afins: o `Date` transborda para março em silêncio.
  return date.getMonth() === Number(month) - 1 && date.getDate() === Number(day) ? date : null
}

/** Dígitos digitados -> valor do contrato. `''` enquanto a data não estiver completa e válida. */
function digitsToValue(mode: DatePickerMode, digits: string, time: string): string {
  if (digits.length !== MASK[mode].size) {
    return ''
  }

  const iso =
    mode === 'month'
      ? `${digits.slice(2)}-${digits.slice(0, 2)}`
      : `${digits.slice(4, 8)}-${digits.slice(2, 4)}-${digits.slice(0, 2)}` +
        (mode === 'datetime' ? `T${digits.slice(8, 10)}:${digits.slice(10, 12)}` : '')

  const date = toDate(mode, iso)
  if (!date) {
    return ''
  }
  if (mode === 'datetime' && (Number(digits.slice(8, 10)) > 23 || Number(digits.slice(10, 12)) > 59)) {
    return ''
  }
  return toValue(mode, date, time)
}

/** Semana ISO por extenso — a faixa completa fica no `title` e no rodapé do painel. */
function weekRange(monday: Date) {
  const sunday = addDays(monday, 6)
  return `${dayMonth.format(monday)} – ${sunday.toLocaleDateString('pt-BR')}`
}

function valueToText(mode: DatePickerMode, value: string): string {
  const date = toDate(mode, value)
  if (!date) {
    return ''
  }
  if (mode === 'week') {
    return `Semana ${pad(getISOWeek(date))} · ${date.getFullYear()}`
  }
  const digits = value.replace(/\D/g, '')
  return mode === 'month'
    ? applyMask(digits.slice(4, 6) + digits.slice(0, 4), mode)
    : applyMask(digits.slice(6, 8) + digits.slice(4, 6) + digits.slice(0, 4) + digits.slice(8), mode)
}

interface CalendarPanelProps {
  mode: DatePickerMode
  selected: Date | null
  time: string
  onPick: (date: Date) => void
  onTimeChange: (time: string) => void
  onClear: () => void
}

function CalendarPanel({ mode, selected, time, onPick, onTimeChange, onClear }: CalendarPanelProps) {
  const today = new Date()
  const [cursor, setCursor] = useState(startOfMonth(selected ?? today))
  const [view, setView] = useState<'days' | 'months'>(mode === 'month' ? 'months' : 'days')

  const step = (direction: number) =>
    setCursor((current) => (view === 'months' ? addYears(current, direction) : addMonths(current, direction)))

  // Sempre 6 linhas: a altura do painel não pula ao trocar de mês.
  const first = startOfISOWeek(startOfMonth(cursor))
  const weeks = Array.from({ length: 6 }, (_, row) =>
    Array.from({ length: 7 }, (_, column) => addDays(first, row * 7 + column)),
  )

  const selectedWeekStart = mode === 'week' && selected ? startOfISOWeek(selected) : null
  const navLabel = 'inline-flex size-7 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground'

  return (
    <div className="w-fit">
      <div className="flex items-center justify-between gap-2 pb-2">
        <button type="button" aria-label="Anterior" className={navLabel} onClick={() => step(-1)}>
          <ChevronLeft className="size-4" />
        </button>
        <button
          type="button"
          className="rounded-md px-2 py-1 text-sm font-medium transition-colors first-letter:uppercase hover:bg-muted disabled:hover:bg-transparent"
          disabled={mode === 'month'}
          onClick={() => setView((current) => (current === 'days' ? 'months' : 'days'))}
        >
          {view === 'months' ? cursor.getFullYear() : `${monthLong.format(cursor)} de ${cursor.getFullYear()}`}
        </button>
        <button type="button" aria-label="Próximo" className={navLabel} onClick={() => step(1)}>
          <ChevronRight className="size-4" />
        </button>
      </div>

      {view === 'months' ? (
        <div className="grid grid-cols-3 gap-1">
          {Array.from({ length: 12 }, (_, index) => {
            const month = new Date(cursor.getFullYear(), index, 1)
            const isSelected = mode === 'month' && selected !== null && isSameMonth(month, selected)
            return (
              <button
                key={index}
                type="button"
                className={cn(
                  'h-8 rounded-md px-3 text-sm transition-colors first-letter:uppercase',
                  isSelected ? 'bg-primary text-primary-foreground' : 'hover:bg-muted',
                  !isSelected && isSameMonth(month, today) && 'font-semibold text-accent',
                )}
                onClick={() => {
                  if (mode === 'month') {
                    onPick(month)
                    return
                  }
                  setCursor(month)
                  setView('days')
                }}
              >
                {shortMonthName(month)}
              </button>
            )
          })}
        </div>
      ) : (
        <div className="flex flex-col gap-1">
          <div
            className={cn(
              'grid gap-1 text-xs text-muted-foreground',
              mode === 'week' ? 'grid-cols-[2rem_repeat(7,2rem)]' : 'grid-cols-7',
            )}
          >
            {mode === 'week' ? <span className="flex size-8 items-center justify-center">Sem</span> : null}
            {WEEKDAYS.map((initial, index) => (
              <span key={index} className="flex size-8 items-center justify-center" title={WEEKDAY_NAMES[index]}>
                {initial}
              </span>
            ))}
          </div>

          {weeks.map((week) => {
            const isSelectedWeek = selectedWeekStart !== null && isSameDay(week[0], selectedWeekStart)

            // Semana ISO é segunda a domingo: com a grade começando na segunda, a semana
            // selecionada é UMA linha inteira — e não o rabicho que sobra na linha seguinte.
            if (mode === 'week') {
              return (
                <button
                  key={week[0].toDateString()}
                  type="button"
                  aria-label={`Semana ${getISOWeek(week[0])} — ${weekRange(week[0])}`}
                  className={cn(
                    'grid grid-cols-[2rem_repeat(7,2rem)] gap-1 rounded-md transition-colors',
                    isSelectedWeek ? 'bg-primary text-primary-foreground' : 'hover:bg-muted',
                  )}
                  onClick={() => onPick(week[0])}
                >
                  <span className={cn(CELL, 'text-xs', !isSelectedWeek && 'text-muted-foreground')}>
                    {getISOWeek(week[0])}
                  </span>
                  {week.map((day) => (
                    <span
                      key={day.toDateString()}
                      className={cn(
                        CELL,
                        !isSelectedWeek && !isSameMonth(day, cursor) && 'text-muted-foreground/60',
                        !isSelectedWeek && isSameDay(day, today) && 'font-semibold text-accent',
                      )}
                    >
                      {day.getDate()}
                    </span>
                  ))}
                </button>
              )
            }

            return (
              <div key={week[0].toDateString()} className="grid grid-cols-7 gap-1">
                {week.map((day) => {
                  const isSelected = selected !== null && isSameDay(day, selected)
                  return (
                    <button
                      key={day.toDateString()}
                      type="button"
                      className={cn(
                        CELL,
                        isSelected ? 'bg-primary text-primary-foreground' : 'hover:bg-muted',
                        !isSelected && !isSameMonth(day, cursor) && 'text-muted-foreground/60',
                        !isSelected && isSameDay(day, today) && 'font-semibold text-accent',
                      )}
                      onClick={() => onPick(day)}
                    >
                      {day.getDate()}
                    </button>
                  )
                })}
              </div>
            )
          })}
        </div>
      )}

      {mode === 'datetime' ? (
        <div className="mt-2 flex items-center gap-2 border-t pt-2">
          <span className="text-xs text-muted-foreground">Hora</span>
          <input
            type="time"
            value={time}
            aria-label="Hora"
            className="h-8 rounded-md border border-input bg-background px-2 text-sm"
            onChange={(event) => onTimeChange(event.target.value)}
          />
        </div>
      ) : null}

      <div className="mt-2 flex items-center justify-between gap-4 border-t pt-2">
        <button
          type="button"
          className="text-xs text-muted-foreground transition-colors hover:text-foreground"
          onClick={onClear}
        >
          Limpar
        </button>
        {mode === 'week' && selectedWeekStart ? (
          <span className="text-xs text-muted-foreground">{weekRange(selectedWeekStart)}</span>
        ) : null}
        <button type="button" className="text-xs font-medium text-primary hover:underline" onClick={() => onPick(today)}>
          {TODAY_LABEL[mode]}
        </button>
      </div>
    </div>
  )
}

/**
 * Campo de data único da plataforma: caixa de texto com máscara + calendário próprio (popover),
 * no lugar do `input[type=date|month|week]` nativo. Motivos de existir:
 *
 * 1. O calendário nativo do Chromium desenha a grade começando no DOMINGO (pt-BR) mas seleciona a
 *    semana ISO (segunda a domingo) — a semana escolhida aparecia partida em duas linhas. Aqui a
 *    grade começa na SEGUNDA e a semana é uma linha só.
 * 2. Aparência nativa não acompanha o tema shadcn/EvMach (e muda por navegador).
 * 3. No nativo o valor fica completo já no primeiro dígito do ano (`0002-08-10`) e vazava para o
 *    pai no meio da digitação (card qn4X72gX). Com a máscara `dd/mm/aaaa` o ano é o ÚLTIMO
 *    segmento, então só existe valor quando a data está inteira.
 */
export function DatePicker({
  mode = 'date',
  value,
  onValueChange,
  pickerLabel = 'Abrir seletor de data',
  className,
  disabled,
  placeholder,
  onBlur,
  onKeyDown,
  ref,
  ...rest
}: DatePickerProps) {
  const [open, setOpen] = useState(false)
  const [text, setText] = useState(() => valueToText(mode, value))
  const [lastValue, setLastValue] = useState(value)
  const [focused, setFocused] = useState(false)

  // O valor é reescrito de fora em vários pontos (filtro padrão, reset de formulário, troca de
  // registro). Fora do foco o pai manda; com o campo em edição o rascunho vence.
  if (value !== lastValue) {
    setLastValue(value)
    if (!focused) {
      setText(valueToText(mode, value))
    }
  }

  const selected = toDate(mode, value)
  const time = mode === 'datetime' && value.length >= 16 ? value.slice(11, 16) : ''

  const publish = (next: string) => {
    if (next !== value) {
      onValueChange(next)
    }
  }

  const pick = (date: Date) => {
    const nextTime = time || `${pad(new Date().getHours())}:${pad(new Date().getMinutes())}`
    const next = toValue(mode, date, nextTime)
    setText(valueToText(mode, next))
    publish(next)
    if (mode !== 'datetime') {
      setOpen(false)
    }
  }

  const clear = () => {
    setText('')
    publish('')
    setOpen(false)
  }

  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Anchor asChild>
        {/* A largura vem no `className` do chamador (`w-44`, `w-full`, ...) e vale para o CAMPO
            inteiro: é o wrapper que a recebe, senão o botão de calendário ancora na largura do
            container do pai e fica solto no meio da tela. */}
        <div className={cn('relative', className)}>
          <input
            {...rest}
            ref={ref}
            type="text"
            inputMode={mode === 'week' ? undefined : 'numeric'}
            autoComplete="off"
            readOnly={mode === 'week'}
            disabled={disabled}
            value={text}
            title={mode === 'week' && selected ? weekRange(selected) : undefined}
            placeholder={placeholder ?? MASK[mode].hint}
            className={cn(INPUT_CLASS, mode === 'week' && 'cursor-pointer')}
            onClick={() => {
              if (mode === 'week' && !disabled) {
                setOpen(true)
              }
            }}
            onChange={(event) => {
              const digits = event.target.value.replace(/\D/g, '').slice(0, MASK[mode].size)
              setText(applyMask(digits, mode))
              // Publica só o que está completo; limpar o campo publica '' (o filtro precisa saber).
              const next = digitsToValue(mode, digits, time)
              if (next || digits.length === 0) {
                publish(next)
              }
            }}
            onFocus={() => setFocused(true)}
            onBlur={(event) => {
              setFocused(false)
              // Digitação parcial não vira valor: o texto volta para o que o pai tem.
              setText(valueToText(mode, value))
              onBlur?.(event)
            }}
            onKeyDown={(event) => {
              if (event.key === 'ArrowDown' && !disabled) {
                event.preventDefault()
                setOpen(true)
              }
              onKeyDown?.(event)
            }}
          />
          <Popover.Trigger
            type="button"
            disabled={disabled}
            className="absolute top-1/2 right-1 inline-flex size-8 -translate-y-1/2 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:pointer-events-none disabled:opacity-50"
          >
            <CalendarDays className="size-4" />
            <span className="sr-only">{pickerLabel}</span>
          </Popover.Trigger>
        </div>
      </Popover.Anchor>

      <PortalNoContainer>
        <Popover.Content
          align="end"
          sideOffset={6}
          className="z-50 rounded-md border bg-popover p-3 text-popover-foreground shadow-md outline-none"
        >
          <CalendarPanel
            mode={mode}
            selected={selected}
            time={time}
            onPick={pick}
            onTimeChange={(next) => {
              if (selected) {
                publish(toValue(mode, selected, next))
              }
            }}
            onClear={clear}
          />
        </Popover.Content>
      </PortalNoContainer>
    </Popover.Root>
  )
}
