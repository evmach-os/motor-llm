import { Navigate, Route, Routes } from 'react-router-dom'
import { AppLayout } from '@/components/layout/AppLayout'
import ConversaPage from '@/pages/ConversaPage'
import DepuracaoPage from '@/pages/DepuracaoPage'
import ModelosPage from '@/pages/ModelosPage'
import ConexoesPage from '@/pages/ConexoesPage'
import DesempenhoPage from '@/pages/DesempenhoPage'
import AprendizadoPage from '@/pages/AprendizadoPage'
import CompararPage from '@/pages/CompararPage'
import AnimacaoPage from '@/pages/AnimacaoPage'
import TresdPage from '@/pages/TresdPage'
import ImagensPage from '@/pages/ImagensPage'
import VideoPage from '@/pages/VideoPage'
import SonsPage from '@/pages/SonsPage'
import VozPage from '@/pages/VozPage'
import ConfiguracoesPage from '@/pages/ConfiguracoesPage'

// Rotas RELATIVAS ao basename (no portal: /motor-llm; no app: /).
export default function App() {
  return (
    <Routes>
      <Route element={<AppLayout />}>
        <Route index element={<ConversaPage />} />
        <Route path="/depuracao" element={<DepuracaoPage />} />
        <Route path="/modelos" element={<ModelosPage />} />
        <Route path="/conexoes" element={<ConexoesPage />} />
        <Route path="/desempenho" element={<DesempenhoPage />} />
        <Route path="/aprendizado" element={<AprendizadoPage />} />
        <Route path="/comparar" element={<CompararPage />} />
        <Route path="/3d" element={<TresdPage />} />
        <Route path="/animacao" element={<AnimacaoPage />} />
        <Route path="/imagens" element={<ImagensPage />} />
        <Route path="/video" element={<VideoPage />} />
        <Route path="/sons" element={<SonsPage />} />
        <Route path="/voz" element={<VozPage />} />
        <Route path="/configuracoes" element={<ConfiguracoesPage />} />
        <Route path="*" element={<Navigate to="/" replace />} />
      </Route>
    </Routes>
  )
}
