// Onde um modelo de texto roda, onde espera e se sobe ao abrir o app. O cartão e o formulário de adicionar usam os mesmos campos.
import { CheckboxField, Field, SelectField } from '@evmach/ui'
import type { ConfigModelo, Placa } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { bytes, nomeDispositivo } from '@/lib/formato'

export function CamposDeUso({ cfg, placas, aoMudar }: { cfg: ConfigModelo; placas: Placa[]; aoMudar: (c: ConfigModelo) => void }) {
  const dispositivos = [
    { value: 'cpu', label: 'CPU' },
    ...placas.map((p) => ({ value: `gpu:${p.indice}`, label: `GPU ${p.indice}`, hint: `${nomeDispositivo(`gpu:${p.indice}`, placas)} · ${bytes(p.vram_livre)} livres` })),
  ]
  const naGpu = cfg.dispositivo !== 'cpu'
  return (
    <div className="space-y-3">
      <div className="grid gap-3 sm:grid-cols-2">
        <Field
          label={
            <RotuloComAjuda
              titulo="Onde roda"
              paraQueServe="Em que o modelo faz as contas: a CPU ou uma placa de vídeo NVIDIA."
              comoConfigurar="Escolha a placa com memória livre suficiente; a CPU serve quando não há placa."
              exemplo="Gemma 4 E2B em Q8: ~148 tokens/s na RTX 3080 Ti, ~53 na GTX 1660 SUPER, ~10 na CPU."
              atencao="Mudar de dispositivo recarrega o modelo e descarta o KV das conversas abertas (elas continuam, refazendo o contexto)."
            >
              onde roda
            </RotuloComAjuda>
          }
        >
          <SelectField value={cfg.dispositivo} onChange={(v) => aoMudar({ ...cfg, dispositivo: v, residencia: v === 'cpu' && cfg.residencia === 'vram' ? 'ram' : cfg.residencia })} options={dispositivos} aria-label="Onde roda" />
        </Field>
        <Field
          label={
            <RotuloComAjuda
              titulo="Onde fica"
              paraQueServe="Onde o modelo espera entre um pedido e outro — quanto mais perto das contas, mais rápido o 1º pedido."
              comoConfigurar="VRAM: pronto na placa (responde na hora). RAM: pesos na memória; na GPU, sobe para a placa no 1º pedido (~1–2 s). Disco: carrega só quando pedirem."
              exemplo="Gemma 4 E2B: do disco ~10 s até o 1º token; da RAM ~2 s; da VRAM, imediato."
              atencao="VRAM e RAM ocupam memória o tempo todo, mesmo sem uso."
            >
              onde fica
            </RotuloComAjuda>
          }
        >
          <SelectField
            value={cfg.residencia}
            onChange={(v) => aoMudar({ ...cfg, residencia: v as ConfigModelo['residencia'] })}
            options={[
              { value: 'vram', label: 'VRAM', disabled: !naGpu, hint: naGpu ? 'na placa, pronto' : 'escolha uma placa em “onde roda”' },
              { value: 'ram', label: 'RAM', hint: 'na memória; sobe para a placa no 1º pedido' },
              { value: 'disco', label: 'disco', hint: 'carrega só quando pedirem' },
            ]}
            aria-label="Onde fica"
          />
        </Field>
      </div>
      <CheckboxField
        label={
          <RotuloComAjuda
            titulo="Pré-carregar ao abrir"
            paraQueServe="Leva o modelo para onde ele fica (acima) assim que o app abre — o 1º pedido não espera a carga."
            comoConfigurar="Ligue no modelo que os outros programas (o jogo) vão usar."
            exemplo="Com o Gemma pré-carregado na VRAM, o primeiro pedido do jogo responde em ~50 ms."
          >
            pré-carregar ao abrir o app
          </RotuloComAjuda>
        }
        checked={cfg.pre_carregar}
        onChange={(v) => aoMudar({ ...cfg, pre_carregar: v })}
      />
    </div>
  )
}
