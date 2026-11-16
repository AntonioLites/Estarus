import { appBridge } from '../core/bridge'
import { useEffect, useMemo, useState, type KeyboardEvent, type MouseEvent } from 'react'
import {
  Activity,
  BarChart3,
  Briefcase,
  Clapperboard,
  Download,
  Github,
  MapPinned,
  Radio,
  Server,
  Star,
  Wrench,
} from 'lucide-react'
import { isFavorite, toggleFavorite, type SidebarFavorite } from '../core/favorites'

type ToolItem = {
  id: string
  page: string
  feature: string
  label: string
  description: string
  color: string
  icon: typeof MapPinned
  adminOnly?: boolean
}

const catalog: ToolItem[] = [
  { id: 'tool-leads', page: 'leads', feature: 'leads', label: 'Mapa comercial', description: 'Mapa y prospección comercial de negocios de tu zona.', color: 'var(--tool-leads)', icon: MapPinned },
  { id: 'tool-video', page: 'video', feature: 'video', label: 'Estudio de vídeo', description: 'Cortes, exportación y análisis de vídeo local.', color: 'var(--tool-video)', icon: Clapperboard },
  { id: 'tool-monitor', page: 'monitor', feature: 'monitor', label: 'Mesa de Pruebas', description: 'Estado del motor, carga concurrente (N streams) y hardware Spark.', color: 'var(--tool-monitor)', icon: Activity },
  { id: 'tool-empleo', page: 'empleo', feature: 'empleo', label: 'Empleo', description: 'Evalúa ofertas: perfil, score e historial local.', color: 'var(--tool-empleo)', icon: Briefcase },
  { id: 'tool-usage', page: 'usage', feature: 'usage', label: 'Uso', description: 'Consumo, actividad y métricas de tu entorno local.', color: 'var(--tool-usage)', icon: BarChart3 },
  // GitHub antes vivía en el riel del chat; se trasladó aquí como herramienta.
  // P2.4: la cuenta la consumen también las herramientas de código del agente
  // (clonar / pull / push), que siguen su propio gate de asiento — la página
  // de gestión es el módulo `github`.
  { id: 'tool-github', page: 'github', feature: 'github', label: 'GitHub', description: 'Cuentas, repos y proyectos: da al agente poder para clonar y sincronizar código.', color: 'var(--tool-monitor)', icon: Github },
  // P2.3: Centralita es un módulo por asiento — el asiento con `centralita`
  // ve la consola en modo lectura; la gestión sigue siendo admin-only.
  { id: 'tool-centralita', page: 'centralita', feature: 'centralita', label: 'Centralita', description: 'Consola admin: asientos, flota IA, límites y stop de emergencia.', color: 'var(--tool-monitor)', icon: Radio },
  // P2.4: el equipo SSH (DGX Spark y compañía) también es módulo por asiento.
  { id: 'tool-spark', page: 'spark', feature: 'spark', label: 'SSH', description: 'Máquinas remotas por SSH: conexión, permisos de la IA y taller remoto del chat.', color: 'var(--tool-monitor)', icon: Server },
]

type ModuleStatus = {
  feature: string
  name: string
  installed: boolean
  allowed: boolean
  needs_download: boolean
  message: string
}

type Entitlements = {
  role: string
  features: string[]
  modules: ModuleStatus[]
  message: string
}

type Bridge = {
  GetEntitlements?: () => Promise<Entitlements>
  GetAccountState?: () => Promise<{ role: string; features: string[] }>
  EnsureToolModule?: (feature: string) => Promise<ModuleStatus>
}

const bridge = () => appBridge<Bridge>()

export default function ToolsView({
  onOpen,
  onFavoritesChange,
}: {
  onOpen: (page: string) => void
  onFavoritesChange?: () => void
}) {
  const [tick, setTick] = useState(0)
  const [ent, setEnt] = useState<Entitlements>({ role: 'admin', features: [], modules: [], message: '' })
  const [busyFeature, setBusyFeature] = useState('')
  const [notice, setNotice] = useState('')
  // P4.6: confirmación con el diálogo propio del producto — el window.confirm
  // nativo rompía el estilo y no respetaba el tema.
  const [downloadAsk, setDownloadAsk] = useState<ToolItem | null>(null)
  const starred = useMemo(() => new Set(catalog.filter((item) => isFavorite(item.id)).map((item) => item.id)), [tick])

  const refresh = async () => {
    const api = bridge()
    try {
      const next = await api?.GetEntitlements?.()
      if (next) {
        setEnt(next)
        return
      }
      const account = await api?.GetAccountState?.()
      if (account) setEnt({ role: account.role || 'admin', features: account.features || [], modules: [], message: '' })
    } catch {
      // ignore
    }
  }

  useEffect(() => {
    void refresh()
  }, [])

  // Catálogo siempre visible: Estarus es monousuario y «todas las
  // herramientas deben de estar disponibles siempre». El único caso cerrado
  // es la consola de Centralita, que exige el rol admin que el asiento local
  // ya tiene de serie (AccountStore.Start); la lista del bridge no puede
  // vaciar esta página.
  const visible = useMemo(() => {
    const isAdmin = ent.role === 'admin'
    return catalog.filter((item) => !item.adminOnly || isAdmin)
  }, [ent])

  const moduleFor = (feature: string) => ent.modules.find((m) => m.feature === feature)

  const openTool = async (item: ToolItem) => {
    setNotice('')
    const mod = moduleFor(item.feature)
    if (mod?.needs_download || (mod && mod.allowed && !mod.installed && ent.role !== 'admin')) {
      // P4.6: la pregunta va al diálogo propio; la descarga arranca al confirmar.
      setDownloadAsk(item)
      return
    }
    onOpen(item.page)
  }

  const runModuleDownload = async (item: ToolItem) => {
    setDownloadAsk(null)
    setNotice('')
    setBusyFeature(item.feature)
    try {
      await bridge()?.EnsureToolModule?.(item.feature)
      await refresh()
    } catch (reason) {
      setNotice(String(reason))
      setBusyFeature('')
      return
    }
    setBusyFeature('')
    onOpen(item.page)
  }

  const toggle = (item: ToolItem, event: MouseEvent | KeyboardEvent) => {
    event.stopPropagation()
    event.preventDefault()
    const fav: SidebarFavorite = { id: item.id, label: item.label, kind: 'page', page: item.page }
    toggleFavorite(fav)
    setTick((value) => value + 1)
    onFavoritesChange?.()
  }

  return (
    <div className="tools-view">
      <header className="page-hero">
        <span className="page-icon"><Wrench size={27} /></span>
        <div>
          <span>Catálogo</span>
          <h1>Herramientas</h1>
          <p>
            Abre una herramienta o márcala con la estrella para fijarla en Glance y en la barra.
          </p>
        </div>
      </header>

      {notice && <p className="centralita-error">{notice}</p>}

      {downloadAsk && (
        <div className="native-modal-backdrop" onMouseDown={(event) => event.target === event.currentTarget && setDownloadAsk(null)}>
          <div className="confirm-dialog">
            <h3>Activar «{downloadAsk.label}»</h3>
            <p>Tu administrador te ha activado esta herramienta. ¿Descargar y preparar el módulo ahora?<br />
              <small>Los datos de usuario no se borran si más adelante se revoca el permiso.</small></p>
            <div>
              <button type="button" onClick={() => setDownloadAsk(null)}>Ahora no</button>
              <button type="button" className="danger" onClick={() => void runModuleDownload(downloadAsk)}>Descargar y abrir</button>
            </div>
          </div>
        </div>
      )}

      <div className="tools-grid">
        {visible.map((item) => {
          const Icon = item.icon
          const fav = starred.has(item.id)
          const mod = moduleFor(item.feature)
          return (
            <button
              key={item.id}
              type="button"
              className={`tool-card-row ${fav ? 'fav' : ''}`}
              style={{ ['--tool-color' as string]: item.color }}
              onClick={() => void openTool(item)}
              disabled={busyFeature === item.feature}
            >
              <span className="tool-card-icon" aria-hidden>
                <Icon size={18} />
              </span>
              <span className="tool-card-copy">
                <span className="tool-card-title">
                  <strong>{item.label}</strong>
                  <span
                    role="button"
                    tabIndex={0}
                    className={`tool-card-star ${fav ? 'on' : ''}`}
                    aria-label={fav ? 'Quitar de favoritos' : 'Añadir a favoritos'}
                    onClick={(event) => toggle(item, event)}
                    onKeyDown={(event) => {
                      if (event.key === 'Enter' || event.key === ' ') {
                        toggle(item, event)
                      }
                    }}
                  >
                    <Star size={14} fill={fav ? 'currentColor' : 'none'} />
                  </span>
                </span>
                <small>{item.description}</small>
                {mod?.needs_download && (
                  <small className="tool-download-hint"><Download size={12} /> Listo para descargar</small>
                )}
              </span>
            </button>
          )
        })}
        {!visible.length && (
          <p className="empty-group">No hay herramientas activadas para tu cuenta todavía.</p>
        )}
      </div>
    </div>
  )
}
