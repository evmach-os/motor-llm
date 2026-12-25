// Texto para voz (docs/VOZ.md): as vozes, o modelo padrão e o teste de uma frase. Baixar, ajustar e as chaves dos provedores ficam
// na tela Modelos, em Áudio.
import { mensagemDeErro } from '@/api/cliente'
import { useVoz } from '@/api/consultas'
import { AtalhoModelos } from '@/components/modelos/Atalho'
import { PadraoAtual } from '@/components/Padroes'
import { TestarFala } from '@/components/voz/TestarFala'
import { Vozes } from '@/components/voz/Vozes'

export default function VozPage() {
  const { data, error } = useVoz()
  if (error) return <p className="text-sm text-destructive">{mensagemDeErro(error)}</p>
  if (!data) return <p className="text-sm text-muted-foreground">carregando…</p>
  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-xl font-semibold">Voz</h1>
        <p className="text-sm text-muted-foreground">Transforma o texto das personagens em fala, sempre com a mesma voz. O texto das falas não é gravado neste computador.</p>
      </div>
      <div className="space-y-2">
        <PadraoAtual funcao="voz" />
        <AtalhoModelos aba="audio" online falta={data.em_uso ? undefined : `Ainda não fala: ${data.motivo}`} />
      </div>
      <TestarFala estado={data} />
      <Vozes estado={data} />
    </div>
  )
}
