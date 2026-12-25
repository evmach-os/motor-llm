// O formulário de um modelo 3D novo: o que gerar, onde (provedor ou neste computador), a imagem ou a malha, a qualidade e
// o preço ANTES de gerar. Sem o aceite, o motor responde 412 e a tela abre o diálogo.
import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { CloudUpload, Loader2, Sparkles } from 'lucide-react'
import { Badge, Button, Card, CardContent, CardHeader, CardTitle, CheckboxField, Field, FieldGrid, Input, SelectField, Tabs, TabsList, TabsTrigger, Textarea } from '@evmach/ui'
import { api, mensagemDeErro } from '@/api/cliente'
import type { EstadoTresd, Pedido3d, Tipo3d, Vista3d } from '@/api/tipos'
import { usePadroes } from '@/api/consultas'
import { useComConsentimento } from '@/components/useComConsentimento'
import { bytes } from '@/lib/formato'
import { textoCusto } from './custo'
import { CampoArquivo, type Arquivo } from './CampoArquivo'
import { Dicas } from './Dicas'
import { OtimizarArquivo } from './Otimizar'

const TIPOS: { value: Tipo3d; label: string }[] = [
  { value: 'imagem', label: 'Imagem → 3D' },
  { value: 'texto', label: 'Texto → 3D' },
  { value: 'textura', label: 'Texturizar um modelo' },
]

const VISTAS: { id: Vista3d; rotulo: string }[] = [
  { id: 'costas', rotulo: 'Costas' },
  { id: 'direita', rotulo: 'Lado direito' },
  { id: 'esquerda', rotulo: 'Lado esquerdo' },
]

/** `inicial`: a imagem que veio da tela Imagens. */
export function NovaTarefa({ estado, aoCriar, inicial }: { estado: EstadoTresd; aoCriar: (id: string) => void; inicial?: { nome: string; url: string } }) {
  const qc = useQueryClient()
  const { rodar, dialogo } = useComConsentimento()
  const [p, setP] = useState<Pedido3d>({ tipo: 'imagem', provedor: '', modelo: '', prompt: '', textura: true, pbr: true, alta: false, faces: null, semente: null })
  const [imagem, setImagem] = useState<Arquivo | null>(inicial ? { ...inicial, tamanho: Math.round((inicial.url.length - inicial.url.indexOf(',')) * 0.75) } : null)
  const [vistas, setVistas] = useState<Partial<Record<Vista3d, Arquivo | null>>>({})
  const [malha, setMalha] = useState<Arquivo | null>(null)
  const [erro, setErro] = useState('')
  const [ocupado, setOcupado] = useState(false)
  const [otimizar, setOtimizar] = useState(false)

  const fazem = estado.provedores.filter((x) => x.modelos.some((m) => m[p.tipo]))
  const locais = estado.local.modelos.filter((m) => p.tipo === 'imagem' || (p.tipo === 'textura' && m.textura))
  const localPronto = locais.some((m) => m.baixado)
  const opcoes = [
    ...(locais.length ? [{ value: 'local', label: 'Neste computador', hint: localPronto ? 'nada sai do computador; sem custo' : 'nenhum modelo baixado (veja abaixo)' }] : []),
    ...fazem.map((x) => ({ value: x.id, label: x.nome, hint: x.chave ? 'com chave; os dados saem do computador' : 'sem chave (grave abaixo)' })),
  ]
  // o escolhido só para esta peça; senão o padrão de Configurações, se faz este tipo; senão o primeiro pronto
  const { data: padroes } = usePadroes()
  const [padrao = '', modeloPadrao = ''] = (padroes?.find((x) => x.funcao === '3d')?.em_uso ?? '').split(/:(.*)/s)
  const serve = (v: string) => opcoes.some((o) => o.value === v)
  const provedor = serve(p.provedor) ? p.provedor : serve(padrao) ? padrao : (fazem.find((x) => x.chave)?.id ?? (localPronto ? 'local' : (opcoes[0]?.value ?? '')))
  const prov = estado.provedores.find((x) => x.id === provedor)
  const modelos = prov?.modelos.filter((m) => m[p.tipo]) ?? []
  const local = provedor === 'local'
  // neste computador: o escolhido, senão o melhor já baixado
  const doLocal = locais.find((m) => m.id === p.modelo) ?? [...locais].reverse().find((m) => m.baixado) ?? locais[0]
  const modelo = (local ? doLocal?.id : (modelos.find((m) => m.id === p.modelo) ?? modelos.find((m) => provedor === padrao && m.id === modeloPadrao) ?? modelos[0])?.id) ?? ''
  // só o TRELLIS.2 usa mais de uma foto; as escolhidas ficam guardadas se a pessoa trocar de modelo
  const aceitaVistas = local && p.tipo === 'imagem' && !!doLocal?.textura
  const comVistas = aceitaVistas ? VISTAS.filter((v) => vistas[v.id]) : []
  const pedido: Pedido3d = { ...p, provedor, modelo }
  const soImagem = provedor === 'fal' || local
  // a imagem já serve de guia: nas APIs de textura, a imagem vence o texto
  const pedeTexto = p.tipo === 'texto' || (p.tipo === 'textura' && !soImagem)
  const falta =
    (p.tipo === 'texto' && !p.prompt.trim()) || (p.tipo === 'imagem' && !imagem) || (p.tipo === 'textura' && (!malha || (!imagem && (soImagem || !p.prompt.trim()))))
  const pronto = local ? !!doLocal?.baixado : !!prov?.chave

  const chaveEstimativa = [provedor, modelo, p.tipo, p.textura, p.pbr, p.alta]
  const { data: est } = useQuery({
    queryKey: ['3d-estimativa', ...chaveEstimativa],
    queryFn: () => api.estimar3d({ ...pedido, prompt: '', faces: null, semente: null }),
    enabled: provedor !== '' && !local,
    staleTime: 60_000,
  })

  const gerar = async () => {
    setErro('')
    setOcupado(true)
    try {
      await rodar(async () => {
        const t = await api.criar3d(pedido, p.tipo === 'texto' ? '' : (imagem?.url ?? ''), p.tipo === 'textura' ? (malha?.url ?? '') : '', Object.fromEntries(comVistas.map((v) => [v.id, vistas[v.id]?.url ?? ''])))
        await qc.invalidateQueries({ queryKey: ['3d'] })
        aoCriar(t.id)
      })
    } catch (e) {
      setErro(mensagemDeErro(e))
    } finally {
      setOcupado(false)
    }
  }

  return (
    <Card>
      <CardHeader className="pb-2">
        <CardTitle className="text-base">Novo modelo 3D</CardTitle>
      </CardHeader>
      <CardContent className="space-y-4">
        <Tabs
          value={otimizar ? 'otimizar' : p.tipo}
          onValueChange={(v) => {
            setOtimizar(v === 'otimizar')
            if (v !== 'otimizar') setP({ ...p, tipo: v as Tipo3d })
          }}
        >
          <TabsList className="h-auto flex-wrap justify-start">
            {TIPOS.map((t) => (
              <TabsTrigger key={t.value} value={t.value}>
                {t.label}
              </TabsTrigger>
            ))}
            <TabsTrigger value="otimizar">Otimizar para jogo</TabsTrigger>
          </TabsList>
        </Tabs>
        {otimizar ? <OtimizarArquivo aoCriar={aoCriar} /> : <>
        {p.tipo === 'textura' && <CampoArquivo rotulo="Modelo (.glb)" dica="glTF binário, até 100 MB" aceita=".glb,model/gltf-binary" atual={malha} aoMudar={setMalha} />}
        {p.tipo !== 'texto' && (
          <CampoArquivo
            rotulo={p.tipo === 'imagem' ? (comVistas.length ? 'Frente do objeto' : 'Imagem do objeto') : `Imagem de referência${soImagem ? '' : ' (ou descreva abaixo)'}`}
            dica="PNG, JPEG ou WebP; um objeto só, inteiro, de preferência com fundo transparente ou liso"
            aceita="image/png,image/jpeg,image/webp"
            atual={imagem}
            aoMudar={setImagem}
            previa
          />
        )}
        {aceitaVistas && (
          <details className="rounded-md border border-border p-3 text-sm">
            <summary className="cursor-pointer font-medium">Mais fotos do mesmo objeto (opcional){comVistas.length > 0 && ` · ${comVistas.length}`}</summary>
            <div className="mt-2 space-y-3">
              <p className="text-muted-foreground">Com elas, o modelo deixa de inventar o que a frente não mostra. A imagem acima passa a ser a frente. O lado direito é o que fica à sua direita quando você olha a frente.</p>
              <div className="grid gap-3 sm:grid-cols-3">
                {VISTAS.map((v) => (
                  <CampoArquivo key={v.id} rotulo={v.rotulo} dica="" aceita="image/png,image/jpeg,image/webp" atual={vistas[v.id] ?? null} aoMudar={(a) => setVistas((x) => ({ ...x, [v.id]: a }))} previa />
                ))}
              </div>
              {comVistas.length === 3 && <p className="text-warning">No nosso teste, com os quatro lados a frente e as costas saíram trocadas. Frente, um lado e costas deu o melhor resultado.</p>}
            </div>
          </details>
        )}
        {pedeTexto && (
          <Field label={p.tipo === 'texto' ? 'descrição' : 'descrição da textura'} hint={prov?.prompt_max ? `${p.prompt.length} de ${prov.prompt_max} caracteres` : undefined}>
            <Textarea
              value={p.prompt}
              onChange={(e) => setP({ ...p, prompt: e.target.value })}
              rows={3}
              disabled={p.tipo === 'textura' && imagem !== null}
              placeholder={p.tipo === 'texto' ? 'um baú medieval de madeira com ferragens enferrujadas, estilo low-poly' : 'couro gasto com arranhões'}
              aria-label="Descrição"
            />
          </Field>
        )}
        <FieldGrid columns={2}>
          <Field label="onde gerar (só desta vez)">
            <SelectField value={provedor} onChange={(v) => setP({ ...p, provedor: v, modelo: '' })} options={opcoes.map((o) => (o.value === padrao ? { ...o, label: `${o.label} (padrão)` } : o))} aria-label="Onde gerar" />
          </Field>
          <Field label="modelo">
            <SelectField
              value={modelo}
              onChange={(v) => setP({ ...p, modelo: v })}
              options={local ? locais.map((m) => ({ value: m.id, label: m.nome, hint: m.baixado ? m.descricao : 'não baixado (veja abaixo)' })) : modelos.map((m) => ({ value: m.id, label: m.id, hint: m.descricao }))}
              aria-label="Modelo"
            />
          </Field>
          {(local || p.tipo !== 'textura') && (
            <Field label="triângulos (opcional)" hint="aproximado; vazio = o provedor decide. Para jogo: 10.000 a 50.000">
              <Input
                type="number"
                min={local && doLocal?.textura ? 1000 : 500}
                max={2000000}
                value={p.faces ?? ''}
                onChange={(e) => setP({ ...p, faces: e.target.value === '' ? null : Math.max(1, Math.floor(Number(e.target.value))) })}
                placeholder="automático"
              />
            </Field>
          )}
        </FieldGrid>
        {local && p.tipo === 'imagem' && doLocal?.textura && <CheckboxField label="com textura (sem ela, sai só a forma)" checked={p.textura} onChange={(v) => setP({ ...p, textura: v })} />}
        {!local && (
          <div className="flex flex-wrap gap-x-6 gap-y-2">
            {p.tipo !== 'textura' && provedor !== 'fal' && <CheckboxField label="com textura" checked={p.textura} onChange={(v) => setP({ ...p, textura: v })} />}
            {provedor !== 'fal' && <CheckboxField label="mapas PBR (metal, rugosidade, normal)" checked={p.pbr && (p.textura || p.tipo === 'textura')} disabled={!p.textura && p.tipo !== 'textura'} onChange={(v) => setP({ ...p, pbr: v })} />}
            <CheckboxField label="qualidade alta" checked={p.alta} onChange={(v) => setP({ ...p, alta: v })} />
          </div>
        )}
        <Dicas tipo={p.tipo} local={local} semTextura={doLocal?.textura === false} variasFotos={comVistas.length > 0} pedeTexto={pedeTexto && !(p.tipo === 'textura' && imagem !== null)} aoUsar={(prompt) => setP({ ...p, prompt })} />
        <div className="space-y-2 rounded-md border border-border bg-muted/40 p-3 text-sm">
          {local ? (
            <p>
              Sem custo e sem internet. {doLocal?.textura ? 'O fundo da imagem é recortado sozinho; um PNG já transparente é usado como está.' : 'Sai uma malha com cor por vértice, sem textura separada, e o fundo da imagem precisa ser transparente ou liso.'}
              {doLocal && ` Usa até ${bytes(doLocal.pico.vram)} da placa e ${bytes(doLocal.pico.ram)} de RAM.`}
            </p>
          ) : (
            <>
              <p>
                Custo previsto: <b>{textoCusto(est?.custo ?? null)}</b>
                {est?.custo?.origem === 'tabela' && <span className="text-muted-foreground"> pela tabela de {estado.tabela_de}</span>}
                {est?.custo?.origem.startsWith('estimado') && <span className="text-muted-foreground"> ({est.custo.origem})</span>}. Quem cobra é o provedor.
              </p>
              <p className="flex flex-wrap items-center gap-2">
                <Badge variant="outline" className="border-warning text-warning">
                  <CloudUpload className="h-3 w-3" /> dados saem do computador
                </Badge>
                {p.tipo === 'texto' ? 'a descrição' : p.tipo === 'imagem' ? 'a imagem (sem os metadados da foto)' : 'o modelo 3D e a referência'} vai para {prov?.nome}.
              </p>
              {prov && <p className="text-xs text-muted-foreground">{prov.aviso}</p>}
            </>
          )}
        </div>
        {erro && <p className="text-sm text-destructive">{erro}</p>}
        <div className="flex flex-wrap items-center gap-3">
          <Button onClick={() => void gerar()} disabled={ocupado || falta || !pronto}>
            {ocupado ? <Loader2 className="h-4 w-4 animate-spin" /> : <Sparkles className="h-4 w-4" />} Gerar
          </Button>
          {!pronto && <span className="text-sm text-muted-foreground">{local ? 'Este modelo ainda não foi baixado: use “Gerenciar modelos”.' : `Sem chave de ${prov?.nome ?? 'um provedor'}: grave em “Provedores online”.`}</span>}
        </div>
        </>}
      </CardContent>
      {dialogo}
    </Card>
  )
}
