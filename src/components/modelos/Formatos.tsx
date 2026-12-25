// Os dois formatos de um modelo de texto, em campos separados: o dos pesos e o do cache da conversa.
import { Field, SelectField } from '@evmach/ui'
import type { ConfigModelo, FormatoCache, FormatosDoModelo, PrecisaoPesos } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { nomeDoFormato } from './abas'

const PESOS: Record<PrecisaoPesos, string> = {
  q8: 'recomendado: metade da memória, mais rápido',
  original: 'como veio do arquivo',
  q6: 'ocupa ainda menos; qualidade e velocidade ainda não medidas',
}
const CACHE: Record<FormatoCache, string> = {
  f32: 'sem perda: o de sempre',
  bf16: 'metade da memória do f32',
  q8: 'cerca de 27% da memória do f32',
  q6: 'cerca de 20% da memória do f32; ainda não medido',
}

/** O que o modelo não aceita fica à vista, desligado, com o motivo. Um formato desligado no motor nem aparece. */
function opcoes<T extends string>(lista: { valor: T; motivo: string }[], dicas: Record<T, string>, atual: T) {
  const l = lista.some((o) => o.valor === atual) ? lista : [...lista, { valor: atual, motivo: 'desligado neste motor' }]
  return l.map((o) => ({ value: o.valor, label: nomeDoFormato(o.valor), hint: o.motivo ? 'não serve neste modelo' : dicas[o.valor], disabled: !!o.motivo }))
}

export function CamposDeFormato({ cfg, formatos, aoMudar }: { cfg: ConfigModelo; formatos: FormatosDoModelo; aoMudar: (c: ConfigModelo) => void }) {
  // o mesmo motivo vale para o Q8 e o Q6: uma vez basta
  const motivos = [...new Set([...formatos.pesos, ...formatos.cache].map((o) => o.motivo).filter(Boolean))]
  return (
    <>
      <Field
        label={
          <RotuloComAjuda
            titulo="Formato do modelo"
            paraQueServe="Quanto espaço cada peso ocupa na memória. O Q8 guarda cada um em 8 bits: metade do original e respostas mais rápidas."
            comoConfigurar="Q8 é o padrão. Use o bf16 (o original) para comparar. O Q6 é experimental: economiza mais, mas a qualidade ainda não foi medida."
            exemplo="No Gemma 4 E2B, o Q8 escolheu a mesma palavra do original em 202 de 202 posições."
            atencao="O arquivo no disco não muda. O motor relê o modelo ao trocar; se ele estiver em uso, a troca vale na próxima carga."
          >
            formato do modelo
          </RotuloComAjuda>
        }
      >
        <SelectField className="w-full" value={cfg.precisao} onChange={(v) => aoMudar({ ...cfg, precisao: v as PrecisaoPesos })} options={opcoes(formatos.pesos, PESOS, cfg.precisao)} aria-label="Formato do modelo" />
      </Field>
      <Field
        label={
          <RotuloComAjuda
            titulo="Formato do cache"
            paraQueServe="O cache é o que o modelo guarda de cada palavra da conversa para não reler tudo. Num formato menor, conversas longas ocupam menos memória."
            comoConfigurar="Deixe em f32 se a memória não falta. Se faltar em conversas longas, tente o bf16 e depois o Q8."
            exemplo="Em bf16, o cache de uma conversa ocupa a metade."
            atencao="É separado do formato do modelo: qualquer combinação que o modelo aceite vale. Menor que f32 há arredondamento."
          >
            formato do cache
          </RotuloComAjuda>
        }
      >
        <SelectField className="w-full" value={cfg.cache} onChange={(v) => aoMudar({ ...cfg, cache: v as FormatoCache })} options={opcoes(formatos.cache, CACHE, cfg.cache)} aria-label="Formato do cache" />
      </Field>
      {motivos.map((m) => (
        <p key={m} className="text-xs text-muted-foreground sm:col-span-full">
          {m}
        </p>
      ))}
    </>
  )
}
