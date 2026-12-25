/**
 * Versão da paleta primitiva canônica exportada em `@evmach/ui/styles/tokens.css`.
 */
export const EVMACH_DESIGN_TOKENS_VERSION = '1.0.0' as const

export { cn } from './cn'

// ── Primitivos (shadcn/Radix) ────────────────────────────────────────────────────────────────────
// Fonte ÚNICA: as telas consomem DAQUI, para não haver duas implementações do mesmo botão.
export { Badge } from './primitives/badge'
export type { BadgeProps } from './primitives/badge'
export { Button, buttonVariants } from './primitives/button'
export { Card, CardHeader, CardFooter, CardTitle, CardDescription, CardContent } from './primitives/card'
export { Checkbox } from './primitives/checkbox'
export {
  Command, CommandDialog, CommandInput, CommandList, CommandEmpty,
  CommandGroup, CommandItem, CommandShortcut, CommandSeparator,
} from './primitives/command'
// Menu do botão direito (e do toque longo). Mesmas classes do dropdown; ver o cabeçalho do arquivo.
export {
  ContextMenu, ContextMenuTrigger, ContextMenuContent, ContextMenuItem,
  ContextMenuCheckboxItem, ContextMenuRadioItem, ContextMenuLabel,
  ContextMenuSeparator, ContextMenuShortcut, ContextMenuGroup,
  ContextMenuPortal, ContextMenuSub, ContextMenuSubContent, ContextMenuSubTrigger,
  ContextMenuRadioGroup,
} from './primitives/context-menu'
export {
  Dialog, DialogPortal, DialogOverlay, DialogTrigger, DialogClose,
  DialogContent, DialogHeader, DialogFooter, DialogTitle, DialogDescription,
} from './primitives/dialog'
export {
  DropdownMenu, DropdownMenuTrigger, DropdownMenuContent, DropdownMenuItem,
  DropdownMenuCheckboxItem, DropdownMenuRadioItem, DropdownMenuLabel,
  DropdownMenuSeparator, DropdownMenuShortcut, DropdownMenuGroup,
  DropdownMenuPortal, DropdownMenuSub, DropdownMenuSubContent, DropdownMenuSubTrigger,
  DropdownMenuRadioGroup,
} from './primitives/dropdown-menu'
// ⚠️ `FormField` daqui é o binding do react-hook-form (controller + contexto), NÃO o campo visual —
// o campo visual é o `Field` de `./field`, e os dois convivem de propósito: um resolve estado de
// formulário, o outro resolve tamanho e rótulo.
export {
  Form, FormField, FormItem, FormLabel, FormControl, FormDescription, FormMessage, useFormField,
} from './primitives/form'
export { Input } from './primitives/input'
export { Label } from './primitives/label'
export { Popover, PopoverTrigger, PopoverAnchor, PopoverContent } from './primitives/popover'
// Onde os balões nascem — `document.body` por padrão; o elemento em TELA CHEIA quando há um (ver o arquivo).
export { PortalContainerProvider, usePortalContainer } from './primitives/portal-container'
export { ScrollArea, ScrollBar } from './primitives/scroll-area'
export {
  Select, SelectGroup, SelectValue, SelectTrigger, SelectContent,
  SelectLabel, SelectItem, SelectSeparator, SelectScrollUpButton, SelectScrollDownButton,
} from './primitives/select'
export { SelectField } from './select-field'
export type { SelectFieldProps, SelectFieldOption } from './select-field'
// Três formas de escolher, de propósito separadas: `SelectField` (lista curta e fixa), `Combobox`
// (lista grande/do servidor, valor fechado) e `AutocompleteField` (o texto digitado É o valor).
export { AutocompleteField } from './autocomplete-field'
export type { AutocompleteFieldProps, AutocompleteOption } from './autocomplete-field'
export { CartaoInformativo } from './cartao-informativo'
export type { CartaoInformativoProps } from './cartao-informativo'
export { Combobox } from './combobox'
export type { ComboboxProps, ComboboxOption } from './combobox'
// Rótulo + controle + grade. É a régua que faz dois campos lado a lado terem o mesmo tamanho — sem
// ela, cada tela improvisa a sua e o formulário fica torto.
export { Field, FieldGrid, CheckboxField } from './field'
export type { FieldProps, CheckboxFieldProps } from './field'
export { Separator } from './primitives/separator'
export { Skeleton } from './primitives/skeleton'
// Faixa contínua (volume, sensibilidade). `<input type="range">` nativo com os tokens do tema — ver
// o cabeçalho do arquivo para por que não é um slider de biblioteca.
export { Slider } from './primitives/slider'
export type { SliderProps } from './primitives/slider'
export { Table, TableHeader, TableBody, TableFooter, TableHead, TableRow, TableCell, TableCaption } from './primitives/table'
export { Tabs, TabsList, TabsTrigger, TabsContent } from './primitives/tabs'
export { Textarea } from './primitives/textarea'
export { Tooltip, TooltipTrigger, TooltipContent, TooltipProvider } from './primitives/tooltip'

// ── Formatação de valor que o usuário lê (moeda, %, documento, data/hora em Brasília) ────────────
export {
  formatCpf, formatCnpj, formatCurrency, formatPercent, formatDate, formatDateTime,
  formatDataPura, formatTime, formatCompetencia, formatPeriodoLote, formatWeekRange,
  diaBrasilia, hojeLocal, competenciaLocal, TZ_BRASILIA,
} from './format'

export { DataTable } from './data-table'
export type { DataTableProps, DataTableGroupBy } from './data-table'
export { DatePicker } from './date-picker'
export type { DatePickerProps, DatePickerMode } from './date-picker'
export { FavoriteToggle } from './favorite-toggle'
export type { FavoriteToggleProps } from './favorite-toggle'
export { IntentBar } from './intent-bar'
export type { IntentBarProps, IntentAction } from './intent-bar'
export { PlanCompareCard } from './plan-compare-card'
export type { PlanCompareCardProps, PlanCompareLine } from './plan-compare-card'
// Markdown seguro (AST → React, nunca HTML cru). Usado pelo chamado e pelo mural de novidades.
export { Markdown, markdownParaHtml, htmlParaMarkdown } from './markdown'
export type { MarkdownProps, OpcoesMarkdownHtml, ReferenciaDeFonte } from './markdown'

// Modo toque (celular/tablet em retrato) — POR APARELHO, nunca por largura. A variante CSS é `toque:`
// (styles/theme.css); este é o mesmo critério para o JS. Ver o cabeçalho de ./toque.
export { CONSULTA_TOQUE, useModoToque, emModoToque } from './toque'
// Peças do modo toque: a ação principal (flutuante no celular quando é "criar")
// e os filtros de listagem (numa folha no celular).
export { AcaoPrincipal } from './acao-principal'
export type { AcaoPrincipalProps } from './acao-principal'
export { Filtros } from './filtros'
export type { FiltrosProps } from './filtros'
