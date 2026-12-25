import {
  useReactTable,
  getCoreRowModel,
  getSortedRowModel,
  getPaginationRowModel,
  flexRender,
  type ColumnDef,
  type Row,
  type RowData,
  type SortingState,
} from '@tanstack/react-table'
import { Fragment, useState, type ReactNode } from 'react'
import { ChevronUp, ChevronDown, ChevronsUpDown, ChevronLeft, ChevronRight } from 'lucide-react'
import { cn } from './cn'

// Permite que cada coluna defina classes utilitárias (ex.: visibilidade responsiva
// `hidden xl:table-cell`) aplicadas tanto no cabeçalho quanto nas células.
declare module '@tanstack/react-table' {
  // TData/TValue precisam casar com a assinatura original do ColumnMeta (declaration merging).
  // eslint-disable-next-line @typescript-eslint/no-unused-vars
  interface ColumnMeta<TData extends RowData, TValue> {
    className?: string
  }
}

export interface DataTableGroupBy<TData> {
  /** Chave do grupo de cada linha (ex.: nome do vendedor). */
  getKey: (row: TData) => string
  /** Cabeçalho do grupo (label, contagem, subtotal). Default: a própria chave. */
  renderHeader?: (key: string, rows: TData[]) => ReactNode
  /**
   * Grupo retrátil, **começando RETRAÍDO**: a tela abre mostrando um resumo por chave (quem, quantos,
   * quanto) em vez de centenas de linhas, e cada grupo se abre sob demanda. O checkbox do grupo
   * continua no cabeçalho, então selecionar tudo de um vendedor não exige expandir.
   */
  collapsible?: boolean
}

export interface DataTableProps<TData> {
  data: TData[]
  columns: ColumnDef<TData>[]
  pageSize?: number
  isLoading?: boolean
  emptyMessage?: string
  /** Enables a leading checkbox column for multi-row selection. */
  selectable?: boolean
  /** Stable id extractor for each row (required when selectable). */
  getRowId?: (row: TData) => string
  /** Currently selected ids (controlled by the parent). */
  selectedIds?: Set<string>
  /** Toggle a single row. */
  onToggleRow?: (id: string) => void
  /** Toggle all currently-rendered (page) rows on/off. */
  onToggleRows?: (ids: string[], select: boolean) => void
  /** Optional predicate to disable selection on specific rows (e.g. read-only rows). */
  isRowSelectable?: (row: TData) => boolean
  /**
   * Agrupa as linhas exibidas pela chave informada, com cabeçalho por grupo e seleção em
   * cascata (checkbox do grupo marca/desmarca todos os filhos selecionáveis).
   * ponytail: agrupamento por página — com paginação ativa um grupo pode se dividir entre
   * páginas e o subtotal considera só a página; use pageSize alto ao agrupar.
   */
  groupBy?: DataTableGroupBy<TData>
  /**
   * Classes extras no `<table>`. O caso de uso é `table-fixed`: no layout automático (padrão) a
   * largura declarada por coluna em `meta.className` é só uma DICA — o conteúdo mínimo vence, colunas
   * de valor curto herdam a largura do próprio cabeçalho, textos longos quebram em várias linhas
   * (esticando a altura) e a soma estoura a área útil. Com `table-fixed` a largura passa a mandar e o
   * `truncate` das células funciona. Opcional para não mudar o layout de quem já usa a grid.
   */
  tableClassName?: string
}

export function DataTable<TData>({
  data, columns, pageSize = 20, isLoading, emptyMessage = 'Nenhum registro encontrado.',
  selectable, getRowId, selectedIds, onToggleRow, onToggleRows, isRowSelectable, groupBy,
  tableClassName,
}: DataTableProps<TData>) {
  const [sorting, setSorting] = useState<SortingState>([])
  // Só os grupos ABERTOS, por chave: a lista nasce vazia, então "retraído" é o estado inicial sem
  // precisar conhecer as chaves antes de renderizar (e grupo novo que aparecer nasce retraído também).
  const [gruposAbertos, setGruposAbertos] = useState<string[]>([])
  const alternarGrupo = (key: string) =>
    setGruposAbertos((atual) => (atual.includes(key) ? atual.filter((k) => k !== key) : [...atual, key]))

  const table = useReactTable({
    data,
    columns,
    getCoreRowModel: getCoreRowModel(),
    getSortedRowModel: getSortedRowModel(),
    getPaginationRowModel: getPaginationRowModel(),
    onSortingChange: setSorting,
    state: { sorting },
    initialState: { pagination: { pageSize } },
  })

  const pageRows = table.getRowModel().rows
  const selectableIds = (rows: Row<TData>[]) =>
    selectable && getRowId
      ? rows.filter((r) => !isRowSelectable || isRowSelectable(r.original)).map((r) => getRowId(r.original))
      : []
  const pageIds = selectableIds(pageRows)
  const allPageSelected = pageIds.length > 0 && !!selectedIds && pageIds.every((id) => selectedIds.has(id))
  const colCount = columns.length + (selectable ? 1 : 0)

  // Grupos na ordem de primeira aparição das linhas (já ordenadas pelo sorting ativo).
  const groups = groupBy
    ? [...pageRows.reduce((acc, row) => {
        const key = groupBy.getKey(row.original)
        const rows = acc.get(key)
        if (rows) { rows.push(row) } else { acc.set(key, [row]) }
        return acc
      }, new Map<string, Row<TData>[]>())]
    : null

  const renderRow = (row: Row<TData>) => {
    const rowId = selectable && getRowId ? getRowId(row.original) : undefined
    const isSelected = rowId !== undefined && !!selectedIds?.has(rowId)
    return (
      <tr
        key={row.id}
        className={cn(
          'border-b border-border hover:bg-muted/50 transition-colors',
          isSelected && 'bg-primary/5',
        )}
      >
        {selectable && (
          <td className="px-4 py-3 w-10">
            {(!isRowSelectable || isRowSelectable(row.original)) && (
              <input
                type="checkbox"
                className="h-4 w-4 cursor-pointer accent-primary align-middle"
                checked={isSelected}
                onChange={() => rowId !== undefined && onToggleRow?.(rowId)}
                aria-label="Selecionar linha"
              />
            )}
          </td>
        )}
        {row.getVisibleCells().map((cell) => (
          <td key={cell.id} className={cn('px-4 py-3 text-foreground', cell.column.columnDef.meta?.className)}>
            {flexRender(cell.column.columnDef.cell, cell.getContext())}
          </td>
        ))}
      </tr>
    )
  }

  return (
    <div className="flex flex-col gap-2">
      <div className="rounded-md border border-border overflow-x-auto">
        <table className={cn('w-full text-sm', tableClassName)}>
          <thead>
            {table.getHeaderGroups().map((hg) => (
              <tr key={hg.id} className="bg-muted border-b border-border">
                {selectable && (
                  // `text-left` explícito: `<th>` nasce com `text-align: center` do navegador (o `<td>`
                  // não), então sem isto o checkbox do cabeçalho ficava ~8px à direita do checkbox de
                  // toda linha — a coluna inteira parecia torta. Os demais `<th>` já traziam o seu.
                  <th className="px-4 py-3 w-10 text-left">
                    <input
                      type="checkbox"
                      className="h-4 w-4 cursor-pointer accent-primary align-middle"
                      checked={allPageSelected}
                      onChange={(e) => onToggleRows?.(pageIds, e.target.checked)}
                      aria-label="Selecionar todos"
                    />
                  </th>
                )}
                {hg.headers.map((header) => (
                  <th
                    key={header.id}
                    className={cn(
                      'px-4 py-3 text-left text-xs font-semibold text-muted-foreground uppercase tracking-wide',
                      header.column.getCanSort() && 'cursor-pointer select-none hover:text-foreground',
                      header.column.columnDef.meta?.className,
                    )}
                    onClick={header.column.getToggleSortingHandler()}
                  >
                    <div className="flex items-center gap-1">
                      {header.isPlaceholder ? null : flexRender(header.column.columnDef.header, header.getContext())}
                      {header.column.getCanSort() && (
                        header.column.getIsSorted() === 'asc' ? <ChevronUp size={12} /> :
                        header.column.getIsSorted() === 'desc' ? <ChevronDown size={12} /> :
                        <ChevronsUpDown size={12} className="opacity-40" />
                      )}
                    </div>
                  </th>
                ))}
              </tr>
            ))}
          </thead>
          <tbody>
            {isLoading ? (
              Array.from({ length: 5 }).map((_, i) => (
                <tr key={i} className="border-b border-border">
                  {selectable && (
                    <td className="px-4 py-3 w-10">
                      <div className="h-4 bg-muted rounded animate-pulse" />
                    </td>
                  )}
                  {table.getVisibleLeafColumns().map((col) => (
                    <td key={col.id} className={cn('px-4 py-3', col.columnDef.meta?.className)}>
                      <div className="h-4 bg-muted rounded animate-pulse" />
                    </td>
                  ))}
                </tr>
              ))
            ) : pageRows.length === 0 ? (
              <tr>
                <td colSpan={colCount} className="px-4 py-8 text-center text-muted-foreground">
                  {emptyMessage}
                </td>
              </tr>
            ) : groups && groupBy ? (
              groups.map(([key, rows]) => {
                const ids = selectableIds(rows)
                const allSelected = ids.length > 0 && !!selectedIds && ids.every((id) => selectedIds.has(id))
                const someSelected = !allSelected && !!selectedIds && ids.some((id) => selectedIds.has(id))
                const aberto = !groupBy.collapsible || gruposAbertos.includes(key)
                return (
                  <Fragment key={key}>
                    <tr className="border-b border-border bg-muted/60">
                      {selectable && (
                        <td className="px-4 py-2 w-10">
                          {ids.length > 0 && (
                            <input
                              type="checkbox"
                              className="h-4 w-4 cursor-pointer accent-primary align-middle"
                              checked={allSelected}
                              ref={(el) => { if (el) el.indeterminate = someSelected }}
                              onChange={(e) => onToggleRows?.(ids, e.target.checked)}
                              aria-label={`Selecionar grupo ${key}`}
                            />
                          )}
                        </td>
                      )}
                      <td colSpan={columns.length} className="px-4 py-2 font-medium text-foreground">
                        {groupBy.collapsible ? (
                          // O cabeçalho INTEIRO é o alvo do clique: o conteúdo é livre (o consumidor
                          // desenha contagem e subtotal), e um botão só na seta viraria alvo de 16px.
                          <button
                            type="button"
                            aria-expanded={aberto}
                            onClick={() => alternarGrupo(key)}
                            className="flex w-full items-center gap-2 text-left"
                          >
                            {aberto ? <ChevronDown className="shrink-0" size={16} /> : <ChevronRight className="shrink-0" size={16} />}
                            <span className="min-w-0 flex-1">
                              {groupBy.renderHeader ? groupBy.renderHeader(key, rows.map((r) => r.original)) : key}
                            </span>
                          </button>
                        ) : (
                          groupBy.renderHeader ? groupBy.renderHeader(key, rows.map((r) => r.original)) : key
                        )}
                      </td>
                    </tr>
                    {aberto && rows.map(renderRow)}
                  </Fragment>
                )
              })
            ) : (
              pageRows.map(renderRow)
            )}
          </tbody>
        </table>
      </div>
      {table.getPageCount() > 1 && (
        <div className="flex items-center justify-between px-1 text-sm text-muted-foreground">
          <span>
            Página {table.getState().pagination.pageIndex + 1} de {table.getPageCount()}
            {' '}· {data.length} registros
          </span>
          <div className="flex items-center gap-2">
            <button
              onClick={() => table.previousPage()}
              disabled={!table.getCanPreviousPage()}
              className="p-1 rounded hover:bg-muted disabled:opacity-40 disabled:cursor-not-allowed"
            >
              <ChevronLeft size={16} />
            </button>
            <button
              onClick={() => table.nextPage()}
              disabled={!table.getCanNextPage()}
              className="p-1 rounded hover:bg-muted disabled:opacity-40 disabled:cursor-not-allowed"
            >
              <ChevronRight size={16} />
            </button>
          </div>
        </div>
      )}
    </div>
  )
}
