// Um modelo de texto que está no disco: onde roda e fica, os formatos, carregar, testar e remover.
import { useState } from 'react'
import { CircleCheck, CircleX, FlaskConical, HardDrive, Loader2, Pencil, Power, Trash2, TriangleAlert } from 'lucide-react'
import { Badge, Button, Card, CardContent, CardHeader, Field, SelectField, cn } from '@evmach/ui'
import { api } from '@/api/cliente'
import type { Adicionado, Baixavel, Config, ConfigModelo, Modelo, Placa, TesteModelo } from '@/api/tipos'
import { RotuloComAjuda } from '@/components/ajuda'
import { SeloNivel } from '@/components/Nivel'
import { NOME_SITUACAO, bytes, ms, nomeDispositivo, num } from '@/lib/formato'
import { NOME_HABILIDADE } from './abas'
import { useAcaoDeModelo } from './atualizar'
import { CamposDeUso } from './CamposDeUso'
import { DialogoEditar } from './Editar'
import { CamposDeFormato } from './Formatos'
import { Licenca } from './ParaBaixar'
import { Barra, BotaoMemoria, DialogoRemover, Erro, Topo } from './partes'

/** O resultado do teste depois do download (ou o teste em andamento). */
function Teste({ teste, etapa, placas }: { teste: TesteModelo | null; etapa?: string; placas: Placa[] }) {
  if (etapa) {
    return (
      <p className="flex items-center gap-2 text-sm text-muted-foreground">
        <Loader2 className="h-4 w-4 animate-spin" /> testando o modelo:{' '}
        {etapa === 'gerando' ? 'fazendo a pergunta de controle…' : etapa === 'na_fila' ? 'esperando o teste de outro modelo terminar…' : 'carregando…'}
      </p>
    )
  }
  if (!teste) return null
  if (!teste.ok) {
    return (
      <p className="flex items-start gap-2 text-sm text-destructive">
        <CircleX className="mt-0.5 h-4 w-4 shrink-0" /> Teste falhou{teste.dispositivo && ` (${nomeDispositivo(teste.dispositivo, placas)})`}: {teste.erro}
      </p>
    )
  }
  return (
    <div className="space-y-1 rounded-md border border-border bg-muted/40 px-3 py-2 text-sm">
      <p className={cn('flex items-center gap-2 font-medium', teste.coerente ? 'text-success' : 'text-warning')}>
        {teste.coerente ? <CircleCheck className="h-4 w-4" /> : <TriangleAlert className="h-4 w-4" />}
        {teste.coerente ? 'Testado: carregou e respondeu certo' : 'Testado: carregou e gerou, mas a resposta não parece certa — confira na Conversa'}
      </p>
      <p className="text-muted-foreground">
        “{teste.resposta}”
      </p>
      <p className="text-xs text-muted-foreground">
        {nomeDispositivo(teste.dispositivo, placas)} · carga {num(teste.carga_s)} s · 1º token {num(teste.ttft_ms, 0)} ms ·{teste.total_ms !== undefined ? ` resposta completa ${ms(teste.total_ms)} ·` : ''} {num(teste.decode_tok_s)} tok/s ·{' '}
        {new Date(teste.quando_ms).toLocaleString('pt-BR')}
      </p>
      {teste.nota && <p className="text-xs text-muted-foreground">{teste.nota}</p>}
    </div>
  )
}

export function CartaoTexto({ m, b, meu, config, placas, testando }: { m: Modelo; b: Baixavel; meu?: Adicionado; config: Config; placas: Placa[]; testando?: string }) {
  const { fazer, erro, ocupado } = useAcaoDeModelo()
  const [remover, setRemover] = useState(false)
  const [editar, setEditar] = useState(false)
  const cfg = config.modelos[m.nome] ?? m.config
  const caps = m.capacidades
  const naMemoria = m.situacao === 'na_ram' || m.situacao === 'na_vram'
  const mudar = (c: ConfigModelo) => void fazer(() => api.gravarConfig({ ...config, modelos: { ...config.modelos, [m.nome]: c } }))
  const carregar = () => void fazer(() => (m.proxima_carga ? api.descarregar(m.nome) : Promise.resolve()).then(() => api.carregar(m.nome, cfg.residencia === 'disco' ? 'ram' : cfg.residencia)))
  return (
    <Card>
      <CardHeader className="pb-2">
        <Topo
          titulo={
            <>
              {b.nome} {m.padrao && <Badge variant="info">padrão</Badge>}
            </>
          }
          caminho={meu?.caminho || m.repositorio || 'modelo local'}
          botao={<BotaoMemoria naMemoria={naMemoria} carregando={m.situacao === 'carregando'} ocupado={ocupado} aoCarregar={carregar} aoTirar={() => void fazer(() => api.descarregar(m.nome))} />}
          selo={
            <Badge variant={m.situacao === 'erro' ? 'destructive' : naMemoria ? 'default' : 'outline'}>
              {NOME_SITUACAO[m.situacao]}
              {m.situacao === 'carregando' && ` ${Math.round(m.progresso * 100)}%`}
            </Badge>
          }
          nota={naMemoria && `${nomeDispositivo(m.dispositivo, placas)} · RAM ${bytes(m.bytes_ram)}${m.bytes_vram > 0 ? ` · VRAM ${bytes(m.bytes_vram)}` : ''}`}
        />
      </CardHeader>
      <CardContent className="space-y-3">
        {m.situacao === 'carregando' && <Barra valor={m.progresso} rotulo={`Carregando o ${b.nome}`} />}
        <Erro>{m.erro}</Erro>
        {m.aviso && <p className="rounded-md border border-warning/30 bg-warning-muted p-2 text-sm text-warning">{m.aviso}</p>}
        <SeloNivel uso={m.uso} />
        <div className="flex flex-wrap items-center gap-1.5">
          {[...b.habilidades.map((h) => NOME_HABILIDADE[h]), ...(caps ? ([['raciocínio', caps.pensamento], ['ferramentas', caps.ferramentas], ['JSON por esquema', caps.json]] as [string, boolean][]).filter(([, v]) => v).map(([n]) => n) : [])].map((n) => (
            <Badge key={n} variant="outline">
              {n}
            </Badge>
          ))}
          <span className="text-xs text-muted-foreground">
            <HardDrive className="inline h-3 w-3" /> {bytes(m.bytes_disco)}
            {m.contexto_max > 0 && ` · contexto ${m.contexto_max.toLocaleString('pt-BR')} tokens`}
          </span>
        </div>
        <CamposDeUso cfg={cfg} placas={placas} aoMudar={mudar} />
        {m.formatos && (
          <div className="grid gap-3 sm:grid-cols-2">
            <CamposDeFormato cfg={cfg} formatos={m.formatos} aoMudar={mudar} />
          </div>
        )}
        {m.proxima_carga && (
          <p role="status" className="text-sm text-warning">
            O modelo está em uso com o formato anterior. O novo vale na próxima carga: use “Recarregar” quando puder.
          </p>
        )}
        {m.arquitetura === 'gemma4' && (
          <Field
            label={
              <RotuloComAjuda
                titulo="Tabela por camada"
                paraQueServe="O Gemma 4 guarda na RAM uma tabela de que cada palavra só lê uma linha. Lida do disco, ela libera essa RAM para o jogo."
                comoConfigurar="Deixe no automático: fica na RAM se houver folga na hora de carregar; senão, no disco."
                exemplo="No Gemma 4 E2B, a tabela no disco baixa a RAM de 5,0 para 2,6 GB."
                atencao="Vale na próxima carga: descarregue e carregue o modelo. No disco, use um SSD."
              >
                tabela por camada
              </RotuloComAjuda>
            }
          >
            <SelectField
              value={cfg.tabela}
              onChange={(v) => mudar({ ...cfg, tabela: v as ConfigModelo['tabela'] })}
              aria-label="Tabela por camada"
              options={[
                { value: 'auto', label: 'automático' },
                { value: 'ram', label: 'na RAM' },
                { value: 'disco', label: 'no disco' },
              ]}
            />
          </Field>
        )}
        <div className="flex flex-wrap gap-2">
          {naMemoria && (
            <Button variant="outline" onClick={carregar} disabled={ocupado}>
              <Power className="h-4 w-4" /> Recarregar
            </Button>
          )}
          <Button variant="outline" onClick={() => void fazer(() => api.testarModelo(m.nome))} disabled={ocupado || testando !== undefined || m.situacao === 'carregando'}>
            <FlaskConical className="h-4 w-4" /> Testar
          </Button>
          {meu && (
            <Button variant="outline" onClick={() => setEditar(true)} disabled={ocupado}>
              <Pencil className="h-4 w-4" /> Editar
            </Button>
          )}
          <Button variant="outline" onClick={() => setRemover(true)} disabled={ocupado || naMemoria || m.padrao || testando !== undefined}>
            <Trash2 className="h-4 w-4" /> {meu?.origem === 'local' ? 'Tirar da lista' : 'Remover'}
          </Button>
        </div>
        {(m.padrao || naMemoria) && <p className="text-xs text-muted-foreground">{m.padrao ? 'Para remover, escolha antes outro modelo padrão em Configurações.' : 'Para remover, descarregue antes.'}</p>}
        <Licenca b={b} />
        <Teste teste={m.teste} etapa={testando} placas={placas} />
        <Erro>{erro}</Erro>
      </CardContent>
      <DialogoRemover
        nome={b.nome}
        apontado={meu?.origem === 'local'}
        detalhe={`Libera ${bytes(m.bytes_disco)} e apaga a configuração dele. Para usar de novo, é preciso baixar outra vez. As conversas abertas com ele são encerradas.`}
        aberto={remover}
        aoFechar={() => setRemover(false)}
        aoRemover={() => {
          setRemover(false)
          void fazer(() => api.removerBaixavel('texto', m.nome))
        }}
      />
      {meu && editar && <DialogoEditar a={meu} aoFechar={() => setEditar(false)} />}
    </Card>
  )
}
