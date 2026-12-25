// Os ajustes e o teste dos modelos que não são de texto, no mesmo lugar em que o cartão de texto tem os dele.
import { CircleCheck, CircleX, Loader2, TriangleAlert } from 'lucide-react'
import { CheckboxField, Field, SelectField, cn } from '@evmach/ui'
import { urlAmostra } from '@/api/cliente'
import type { AjusteModelo, Baixavel, Placa, TesteDeModelo } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { nomeDispositivo } from '@/lib/formato'

/** Onde fica (só quem escolhe) e pré-carregar. */
export function AjustesDeCarga({ b, ajuste, escolhe, ocupado, aoMudar }: { b: Baixavel; ajuste: AjusteModelo; escolhe: boolean; ocupado: boolean; aoMudar: (a: AjusteModelo) => void }) {
  const midia = b.funcao === 'imagem' || b.funcao === 'video'
  const vizinhos = midia ? 'de imagem ou vídeo' : b.funcao === 'voz' ? 'de voz' : 'de transcrição'
  return (
    <div className="space-y-3">
      {escolhe && (
        <Field
          className="max-w-sm"
          label={
            <RotuloComAjuda
              titulo="Onde fica"
              paraQueServe="Onde o modelo espera entre um pedido e outro, enquanto está carregado."
              comoConfigurar="Automático: na placa, se sobrar espaço para gerar; senão, na RAM. VRAM: sempre na placa, o mais rápido. RAM: deixa a placa livre entre os pedidos."
              exemplo="Para jogar e gerar imagens de vez em quando, use RAM."
              atencao="Vale quando o modelo está carregado. Se ele não couber na VRAM, o motor avisa e não carrega. Mudar relê o modelo."
            >
              onde fica
            </RotuloComAjuda>
          }
        >
          <SelectField
            className="w-full"
            disabled={ocupado}
            value={ajuste.fica}
            onChange={(v) => aoMudar({ ...ajuste, fica: v as AjusteModelo['fica'] })}
            options={[
              { value: 'auto', label: 'automático', hint: 'na placa, se couber com folga' },
              { value: 'vram', label: 'VRAM', hint: 'na placa, pronto' },
              { value: 'ram', label: 'RAM', hint: 'vai para a placa só ao gerar' },
            ]}
            aria-label="Onde fica"
          />
        </Field>
      )}
      <CheckboxField
        label={
          <RotuloComAjuda
            titulo="Pré-carregar ao abrir"
            paraQueServe="Leva o modelo para a memória assim que o app abre: o primeiro pedido não espera a leitura do disco."
            comoConfigurar={`Ligue no que você mais usa. Só um modelo ${vizinhos} pode ser pré-carregado: ligar este desliga o outro.`}
            exemplo="Com o Z-Image Turbo pré-carregado, a primeira imagem sai em metade do tempo."
            atencao="Ele não sai por ficar parado: ocupa memória até você tirar, ou até outro modelo ou um jogo com memória reservada precisar dela."
          >
            pré-carregar ao abrir o app
          </RotuloComAjuda>
        }
        disabled={ocupado}
        checked={ajuste.pre_carregar}
        onChange={(v) => aoMudar({ ...ajuste, pre_carregar: v })}
      />
    </div>
  )
}

/** O teste em andamento, ou o resultado do último. */
export function ResultadoDoTeste({ b, etapa, teste, placas }: { b: Baixavel; etapa?: string; teste?: TesteDeModelo; placas: Placa[] }) {
  if (etapa !== undefined)
    return (
      <p role="status" className="flex items-center gap-2 text-sm text-muted-foreground">
        <Loader2 className="h-4 w-4 shrink-0 animate-spin" /> testando: {etapa === 'na_fila' ? 'esperando outro teste terminar' : etapa}
      </p>
    )
  if (!teste) return null
  if (!teste.ok)
    return (
      <p className="flex items-start gap-2 text-sm text-destructive">
        <CircleX className="mt-0.5 h-4 w-4 shrink-0" /> Teste falhou: {teste.erro}
      </p>
    )
  const onde = /^(cpu|gpu:\d+)$/.test(teste.dispositivo) ? nomeDispositivo(teste.dispositivo, placas) : teste.dispositivo
  return (
    <div className="flex items-start gap-3 rounded-md border border-border bg-muted/40 px-3 py-2 text-sm">
      {teste.amostra && <img src={urlAmostra(b.funcao, b.id, teste.quando_ms)} alt="o que saiu no teste" className="h-20 w-20 shrink-0 rounded border border-border object-contain" />}
      <div className="min-w-0 space-y-1">
        <p className={cn('flex items-start gap-2 font-medium', teste.coerente ? 'text-success' : 'text-warning')}>
          {teste.coerente ? <CircleCheck className="mt-0.5 h-4 w-4 shrink-0" /> : <TriangleAlert className="mt-0.5 h-4 w-4 shrink-0" />}
          {teste.coerente ? 'Testado: funcionou' : 'Testado: rodou, mas o resultado não parece certo'}
        </p>
        <p className="break-words text-muted-foreground">{teste.resumo}</p>
        <p className="text-xs text-muted-foreground">
          {onde && `${onde} · `}
          {teste.total_s.toFixed(1).replace('.', ',')} s · {new Date(teste.quando_ms).toLocaleString('pt-BR')}
        </p>
      </div>
    </div>
  )
}
