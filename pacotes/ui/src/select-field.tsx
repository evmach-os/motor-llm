// Select de UMA opção com a API simples de sempre — `{ value, onChange, options }` —, renderizado
// com o `Select` (Radix) do design system.
//
// Por que existe: o compound do Radix (`Select` + `SelectTrigger` + `SelectValue` + `SelectContent` +
// `SelectItem`) são cinco componentes e ~12 linhas de JSX POR CAMPO. Cada tela que não quer pagar
// isso cai de volta no `<select>` nativo, e o produto passa a ter dois selects diferentes — que foi
// exatamente o que aconteceu. Aqui a plumbing mora uma vez.
//
// Três diferenças de comportamento em relação ao `<select>` nativo, todas deliberadas:
//   • **Largura fixa** por padrão. A do nativo acompanha a opção mais longa, então a barra de filtros
//     inteira se redesenha a cada troca de valor. Passe `className` para mudar.
//   • **Valor vazio.** O Radix não aceita `value=""` num item (string vazia é "sem valor"), então a
//     opção "todos/nenhum" é declarada em `emptyOption` e mapeada internamente para uma sentinela.
//   • `onChange` recebe o VALOR, não o evento.
//
// 🔴 A ALTURA é do `SelectTrigger`, e não se sobrescreve aqui (set/2026). Este arquivo chegou a
// carimbar `h-9` — 4px a menos que TODO o resto da família (`Input`, `SelectTrigger`, `DatePicker` e
// `Button` default são `h-10`). O efeito é um formulário visivelmente torto sempre que um campo de
// digitar fica ao lado de um select, e ele não aparece em nenhum lugar isolado: cada componente,
// sozinho, está certo. Foi assim que a diferença sobreviveu — reclamada como "cada campo tem seu
// próprio tamanho, parece não seguir a biblioteca", que é exatamente o que era.
// ⛔ Altura de campo se decide UMA vez, no primitivo. Composto que a redefine vira dialeto.
import { cn } from './cn'
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectTrigger,
  SelectValue,
} from './primitives/select'

export interface SelectFieldOption {
  value: string
  label: string
  disabled?: boolean
  /** Texto pequeno abaixo do rótulo — motivo de estar desabilitada, por exemplo. */
  hint?: string
  /** Título do grupo. As opções do mesmo grupo devem vir seguidas; sem ele, a opção fica solta. */
  group?: string
}

export interface SelectFieldProps {
  value: string
  onChange: (value: string) => void
  options: SelectFieldOption[]
  /** Rótulo da opção de valor VAZIO (ex.: "Todos"). Omitido, a lista não tem opção vazia. */
  emptyOption?: string
  placeholder?: string
  disabled?: boolean
  className?: string
  'aria-label'?: string
  id?: string
}

/** As opções em blocos seguidos do mesmo grupo. */
function emGrupos(options: SelectFieldOption[]): { group?: string; itens: SelectFieldOption[] }[] {
  const blocos: { group?: string; itens: SelectFieldOption[] }[] = []
  for (const o of options) {
    const ultimo = blocos[blocos.length - 1]
    if (ultimo && ultimo.group === o.group) ultimo.itens.push(o)
    else blocos.push({ group: o.group, itens: [o] })
  }
  return blocos
}

/** Sentinela interna: o Radix reserva `""` para "sem valor", então o vazio precisa de outro nome. */
const VAZIO = '__vazio__'

// ⚠️ A sentinela SÓ pode entrar quando existe o item que a casa (`emptyOption` declarada). O Radix
// mostra o `placeholder` por uma única condição — `value === "" || value === undefined` — e escreve o
// rótulo do escolhido portando o texto do `SelectItem` selecionado para dentro do gatilho. Com
// `"__vazio__"` e nenhum item de mesmo valor, as duas coisas falham ao mesmo tempo: não é vazio (some
// o placeholder) e não há item (não vem rótulo), então o campo fica EM BRANCO — parecendo lista que
// não carregou, no lugar de "Selecione um produto".
function valorParaRadix(value: string, temOpcaoVazia: boolean): string {
  return value === '' && temOpcaoVazia ? VAZIO : value
}

// ⛔ `''` NUNCA vem de uma escolha de quem usa a tela: o Radix recusa `value=""` num `SelectItem`, e a
// opção "todos/nenhum" viaja pela sentinela acima. Quando ele emite `''`, é ECO do `<select>`
// escondido que ele mantém para o formulário nativo (`SelectBubbleInput`): a cada troca de valor
// aquele efeito faz `select.value = novo` e dispara um `change` — e, se AINDA não existe `<option>`
// com aquele valor, o DOM devolve `''`, que o Radix repassa cru ao `onValueChange`.
//
// Isso morde exatamente o campo preenchido por código antes da lista chegar (formulário de edição:
// `reset()` com o id salvo enquanto o catálogo ainda carrega). O eco apagava o valor DO FORMULÁRIO —
// o vínculo sumia da tela e o registro não salvava mais, com cara de "a lista não carregou".
function ehEcoDoSelectEscondido(escolhido: string): boolean {
  return escolhido === ''
}

export function SelectField({
  value,
  onChange,
  options,
  emptyOption,
  placeholder = 'Selecione…',
  disabled,
  className,
  id,
  ...rest
}: SelectFieldProps) {
  return (
    <Select
      value={valorParaRadix(value, emptyOption !== undefined)}
      onValueChange={(escolhido) => {
        if (ehEcoDoSelectEscondido(escolhido)) return
        onChange(escolhido === VAZIO ? '' : escolhido)
      }}
      disabled={disabled}
    >
      <SelectTrigger id={id} aria-label={rest['aria-label']} className={cn('w-44', className)}>
        <SelectValue placeholder={placeholder} />
      </SelectTrigger>
      <SelectContent>
        {emptyOption !== undefined && <SelectItem value={VAZIO}>{emptyOption}</SelectItem>}
        {emGrupos(options).map((bloco, i) => (
          <SelectGroup key={`${i}:${bloco.group ?? ''}`}>
            {bloco.group && <SelectLabel>{bloco.group}</SelectLabel>}
            {bloco.itens.map((opcao) => (
              // ⚠️ A dica vai pela prop `hint` e NÃO como filho: filho é `ItemText`, e o Radix copia o `ItemText` do
              //    escolhido para o gatilho — a dica aparecia DENTRO do campo fechado, em duas linhas desalinhadas.
              <SelectItem key={opcao.value} value={opcao.value} disabled={opcao.disabled} hint={opcao.hint}>
                {opcao.label}
              </SelectItem>
            ))}
          </SelectGroup>
        ))}
      </SelectContent>
    </Select>
  )
}
