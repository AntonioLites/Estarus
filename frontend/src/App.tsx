import { useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react'
import {
  Activity,
  BarChart3,
  Briefcase,
  Check,
  ChevronRight,
  CircleHelp,
  Clapperboard,
  FolderKanban,
  Library,
  ListChecks,
  MapPinned,
  PanelLeftClose,
  PanelLeftOpen,
  Plus,
  Radio,
  ScrollText,
  Star,
  Wrench,
  X,
} from 'lucide-react'
import LeadsView from './views/LeadsView'
import LibraryView from './views/LibraryView'
import HelpView from './views/HelpView'
import SettingsView, {
  type SettingsTab,
  type TextSize,
  type ChatFont,
  type ThemeId,
  type UiScale,
  type RadiusScale,
  type ShellLayout,
} from './views/SettingsView'
import VideoStudioView from './views/VideoStudioView'
import ProjectsView from './views/ProjectsView'
import NewWorkspace from './views/NewWorkspace'
import MonitorView from './views/MonitorView'
import UsageView from './views/UsageView'
import ToolsView from './views/ToolsView'
import EmpleoView from './views/EmpleoView'
import CentralitaView from './views/CentralitaView'
import EstarusControlView from './views/EstarusControlView'
import SparkView from './views/SparkView'
import GitHubView from './views/GitHubView'
import { ConnectionButtons, GlanceConnectionButtons } from './components/ConnectionButtons'
import ChatsSidePanel, { readChatsPanelWidth } from './views/ChatsSidePanel'
import UpdateModal from './components/UpdateModal'
import { HostKeyPromptModal } from './components/HostKeyPromptModal'
import { ChatSessionsList } from './views/ChatSessionsNav'
import { readUserProfile, type UserProfile } from './views/ProfilePanel'
import { readFavorites, type SidebarFavorite } from './core/favorites'
import { forgetChatViewState } from './core/workspace'
import { normalizeLegacyPage } from './core/legacyPages'
import { readAdminPrefs } from './core/adminPrefs'
import { startUpdatePoller, onWindowRefocus } from './core/updatePoll'
import { checkForUpdate, isAutoUpdateEnabled, type UpdateInfo } from './core/updater'
import { applyWindowGlass, DEFAULT_THEME, fetchWindowGlass, readWindowGlass, saveWindowGlass } from './core/appearance'
import { readIconLabels, saveIconLabels } from './core/labels'
import { WindowChrome } from './components/WindowChrome'
import ConnectingSplash from './components/ConnectingSplash'
import type { HubAIState } from './views/ModelHubPanel'
import { APP_VERSION } from './core/version'
import { canAccessPage } from './core/pageAccess'
import { appBridge as wailsApp } from './core/bridge'
import ChatLogsView from './views/ChatLogsView'
import { appRuntime } from './core/app-runtime'
import type { PlanProposal } from './components/PlanApprovalModal'
import type { TodoItem } from './views/NewWorkspace'

type Page = 'home' | 'projects' | 'tools' | 'leads' | 'video' | 'monitor' | 'usage' | 'library' | 'settings' | 'empleo' | 'centralita' | 'control' | 'spark' | 'github' | 'logs' | 'help'
type GlanceDockEdge = 'top' | 'bottom' | 'left' | 'right'

type TopbarUpdate = { available: boolean; latest_version: string; notes?: string }

type EntitlementsSnapshot = {
  role: string
  features: string[]
}

type AppBridge = {
  CheckForUpdates?: () => Promise<TopbarUpdate>
  GetEntitlements?: () => Promise<EntitlementsSnapshot>
  SetAgentWorkspaceRoot?: (path: string) => Promise<string>
  IsCoworkGenerating?: () => Promise<boolean>
  GetLocalAIState?: () => Promise<HubAIState>
  UseCentralitaProvider?: () => Promise<HubAIState>
  SyncSparkAccount?: () => Promise<unknown>
  PendingPlanStates?: () => Promise<Array<{ session_id: string; turn_id: string; plan?: PlanProposal }>>
  GetPendingPlan?: (sessionID: string) => Promise<{ session_id: string; turn_id: string; plan?: PlanProposal } | null>
  ResolveAgentPlanApproval?: (sessionID: string, turnID: string, approve: boolean) => Promise<void>
  ListSessionTodos?: (sessionID: string) => Promise<TodoItem[]>
  ReadSessionLog?: (sessionID: string, kind: string) => Promise<string>
}

type PendingPlanUI = { session_id: string; turn_id: string; plan: PlanProposal }
type ApprovedPlanUI = { session_id: string; plan: PlanProposal; approved_at: string }

/** Páginas que requieren feature de asiento (admin siempre puede). La regla
 *  vive en core/pageAccess.ts, sola y sin React, para probarla con vitest. */

const navigation = [
  { id: 'home' as Page, label: 'Nuevo', icon: Plus },
  { id: 'projects' as Page, label: 'Proyectos', icon: FolderKanban },
  { id: 'tools' as Page, label: 'Herramientas', icon: Wrench },
  { id: 'help' as Page, label: 'Ayuda', icon: CircleHelp },
]

const toolMeta: Record<string, { label: string; icon: typeof MapPinned; color: string }> = {
  leads: { label: 'Mapa comercial', icon: MapPinned, color: 'var(--tool-leads)' },
  video: { label: 'Estudio de vídeo', icon: Clapperboard, color: 'var(--tool-video)' },
  monitor: { label: 'Mesa de Pruebas', icon: Activity, color: 'var(--tool-monitor)' },
  empleo: { label: 'Empleo', icon: Briefcase, color: 'var(--tool-empleo)' },
  usage: { label: 'Uso', icon: BarChart3, color: 'var(--tool-usage)' },
  centralita: { label: 'Centralita', icon: Radio, color: 'var(--tool-monitor)' },
}

const pageTitles: Record<Page, string> = {
  home: 'Nuevo',
  projects: 'Proyectos',
  tools: 'Herramientas',
  help: 'Ayuda',
  leads: 'Mapa comercial',
  video: 'Estudio de vídeo',
  monitor: 'Mesa de Pruebas',
  usage: 'Uso',
  library: 'Biblioteca',
  settings: 'Ajustes',
  empleo: 'Empleo',
  centralita: 'Centralita',
  control: 'Estarus Control',
  spark: 'Spark · SSH',
  github: 'GitHub',
  logs: 'Logs',
}

const glanceFavoritePages = new Set(['leads', 'video', 'monitor', 'empleo', 'usage', 'centralita'])
const glanceFavoriteToolIds = new Set([
  'tool-leads',
  'tool-video',
  'tool-monitor',
  'tool-empleo',
  'tool-usage',
  'tool-centralita',
])

function appBridge(): AppBridge | undefined {
  return wailsApp<AppBridge>()
}

function normalizePlanProposal(input: unknown): PlanProposal {
  const raw = (input || {}) as Record<string, unknown>
  return {
    objective: String(raw.objective || ''),
    steps: Array.isArray(raw.steps) ? raw.steps.map(String) : [],
    files: Array.isArray(raw.files) ? raw.files.map(String) : [],
    raw: String(raw.raw || ''),
  }
}

/**
 * WorkSummaryPanel: barra-resumen del trabajo fija en la esquina superior
 * derecha (estilo ZCode: se ve lo que se está haciendo y los todos se van
 * marcando). NO se superpone abajo a la izquierda; usa la esquina con espacio.
 */
function WorkSummaryPanel({
  pendingPlan,
  approvedPlan,
  finished,
  todos,
  tasks,
  onClose,
  onApprove,
  onReject,
  onCopyLogs,
  logsCopied,
}: {
  pendingPlan: PendingPlanUI | null
  approvedPlan?: ApprovedPlanUI | null
  finished?: boolean
  todos: TodoItem[]
  tasks: Record<string, string>
  onClose: () => void
  onApprove?: () => void
  onReject?: () => void
  onCopyLogs?: () => void
  logsCopied?: boolean
}) {
  const plan = pendingPlan?.plan || approvedPlan?.plan || null
  const steps = (plan?.steps || []).filter(Boolean)
  const files = (plan?.files || []).filter(Boolean)
  const taskEntries = Object.entries(tasks) as [string, string][]
  const normalizedStatus = (status: string) => {
    const lower = String(status || 'pending').trim().toLowerCase()
    if (lower === 'done' || lower === 'terminado' || lower === 'completado') return 'completed'
    if (lower === 'running') return 'in_progress'
    return lower
  }
  const empty = !pendingPlan && !approvedPlan && todos.length === 0 && taskEntries.length === 0
  // El subtítulo respeta la paridad ZCode: mientras el plan corre se dice
  // «Plan aprobado — ejecutandose»; cuando la tarea terminó al completo
  // (cowork:turn-done sin error) el plan se muestra como terminado.
  const statusText = pendingPlan
    ? 'Plan pendiente de aprobación'
    : approvedPlan && finished
      ? 'Plan terminado ✓ — tarea completa'
      : approvedPlan
        ? 'Plan aprobado — ejecutandose'
        : empty
          ? 'Ninguna actividad todavía'
          : 'En curso…'

  return (
    <aside className="work-summary-panel" role="status" aria-label="Resumen del trabajo">
      <header className="work-summary-head">
        <span className="work-summary-herald" aria-hidden>
          <ListChecks size={15} />
        </span>
        <div>
          <strong>Resumen del trabajo</strong>
          <small>{statusText}</small>
        </div>
        {onCopyLogs ? (
          <button
            type="button"
            className="work-summary-copylogs"
            onClick={onCopyLogs}
            title={'Copiar los logs de esta sesión (carpeta %APPDATA%\\Estarus\\logs) al portapapeles'}
            aria-label="Copiar logs de la sesión"
          >
            {logsCopied ? <Check size={13} /> : <ScrollText size={13} />}
            <span>{logsCopied ? 'Copiado' : 'Copiar logs'}</span>
          </button>
        ) : null}
        <button type="button" className="work-summary-close" onClick={onClose} aria-label="Cerrar resumen">
          <X size={13} />
        </button>
      </header>

      {plan ? (
        <div className="work-summary-plan">
          {plan.objective ? <p className="work-summary-objective">{plan.objective}</p> : null}
          {steps.length > 0 && (
            <ol className={`work-summary-steps${finished ? ' done' : ''}`}>
              {steps.map((step, index) => (
                <li key={index}>{finished ? <Check size={12} /> : null}{step}</li>
              ))}
            </ol>
          )}
          {files.length > 0 && (
            <div className="work-summary-files">
              <strong className="plan-section-title">Archivos</strong>
              <div className="work-summary-filechips">
                {files.map((file, index) => (
                  <code key={index} title={file}>{file}</code>
                ))}
              </div>
            </div>
          )}
          {pendingPlan ? (
            <div className="work-summary-actions">
              <button type="button" className="approve" onClick={onApprove}><Check size={13} /> Aprobar</button>
              <button type="button" className="reject" onClick={onReject}><X size={13} /> Rechazar</button>
            </div>
          ) : null}
        </div>
      ) : null}

      {todos.length > 0 && (
        <ul className="work-summary-todos">
          {todos.map((todo, index) => {
            const status = normalizedStatus(todo.status || 'pending')
            const done = status === 'completed'
            const active = status === 'in_progress'
            return (
              <li key={`${index}-${todo.content}`} className={`${done ? 'done' : ''} ${active ? 'active' : ''}`}>
                {done ? <Check size={12} /> : <span className="work-todo-dot" aria-hidden />}
                <span>{todo.content}</span>
              </li>
            )
          })}
        </ul>
      )}

      {taskEntries.length > 0 && (
        <div className="work-summary-tasks">
          {taskEntries.map(([id, status]) => (
            <span key={id} className={`work-summary-task ${status === 'running' ? 'running' : 'done'}`}>
              {status === 'running' ? '↻' : '✓'} {id}
            </span>
          ))}
        </div>
      )}

      {empty && (
        <div className="work-summary-empty">Aún no hay resumen del trabajo en esta conversación. Los planes, todos y tareas aparecerán aquí mientras trabajes.</div>
      )}
    </aside>
  )
}

function Sidebar({
  page,
  onNavigate,
  collapsed,
  onToggle,
  profile,
  onOpenSettings,
  onOpenUpdates,
  updateAvailable,
  favorites,
  activeSessionId,
  onOpenSession,
  onNewChat,
  onSessionDeleted,
  showChatLogs,
  busySessions,
  canSpark,
}: {
  page: Page
  onNavigate: (page: Page) => void
  collapsed: boolean
  onToggle: () => void
  profile: UserProfile
  onOpenSettings: () => void
  onOpenUpdates: () => void
  updateAvailable: boolean
  favorites: SidebarFavorite[]
  busySessions?: Record<string, true>
  activeSessionId?: string
  onOpenSession: (sessionId: string) => void
  onNewChat?: () => void
  onSessionDeleted?: (sessionId: string) => void
  showChatLogs: boolean
  canSpark: boolean
}) {
  const initial = (profile.name || 'E').trim().charAt(0).toUpperCase() || 'E'
  return (
    <aside className={`sidebar ${collapsed ? 'collapsed' : ''}`}>
      <div className="brand-row">
        <button
          className="brand-button"
          onClick={() => onNavigate('home')}
          aria-label="Ir a Nuevo"
          title="Estarus"
        >
          {collapsed ? (
            <span className="brand-initial">E</span>
          ) : (
            <span>
              <strong>Estarus</strong>
              <small>v{APP_VERSION}</small>
            </span>
          )}
        </button>
        {/* Mismo único aviso que en Glance: píldora junto a la marca (interfaz Clásica). */}
        {updateAvailable && !collapsed && (
          <button
            type="button"
            className="brand-update-pill"
            onClick={onOpenUpdates}
            title="Actualizar Estarus"
            aria-label="Actualizar Estarus"
          >
            Actualizar
          </button>
        )}
        <button className="icon-button subtle rail-btn" onClick={onToggle} aria-label={collapsed ? 'Expandir menú' : 'Contraer menú'}>
          {collapsed ? <PanelLeftOpen size={18} /> : <PanelLeftClose size={18} />}
        </button>
      </div>

      <nav className="primary-nav" aria-label="Navegación principal">
        {!collapsed && <span className="nav-label">Espacio</span>}
        {navigation.map((item) => {
          const Icon = item.icon
          return (
            <button
              key={item.id}
              className={page === item.id ? 'active' : ''}
              onClick={() => {
                if (item.id === 'home') onNewChat?.()
                else onNavigate(item.id)
              }}
              title={item.label}
              aria-label={item.label}
            >
              <span className="nav-ico"><Icon size={18} /></span>
              {!collapsed && <span>{item.label}</span>}
            </button>
          )
        })}

        {showChatLogs && (
          <button
            className={page === 'logs' ? 'active' : ''}
            onClick={() => onNavigate('logs')}
            title="Logs"
            aria-label="Logs"
          >
            <span className="nav-ico"><ScrollText size={18} /></span>
            {!collapsed && <span>Logs</span>}
          </button>
        )}

        {favorites.length > 0 && (
          <>
            {!collapsed && <span className="nav-label tools-label">Favoritos</span>}
            {favorites.map((item) => {
              const meta = item.kind === 'page' && item.page ? toolMeta[item.page] : null
              const Icon = meta?.icon || Star
              return (
                <button
                  key={item.id}
                  className={item.kind === 'page' && item.page === page ? 'active' : ''}
                  title={item.label}
                  aria-label={item.label}
                  onClick={() => {
                    if (item.kind === 'page' && item.page && item.page in pageTitles) onNavigate(item.page as Page)
                    else {
                      onNavigate('projects')
                      sessionStorage.setItem('estarus_focus_project', item.id)
                    }
                  }}
                >
                  {meta ? (
                    <span className="tool-icon" style={{ '--tool-color': meta.color } as React.CSSProperties}><Icon size={17} /></span>
                  ) : (
                    <span className="nav-ico"><Star size={16} fill="currentColor" /></span>
                  )}
                  {!collapsed && <span>{item.label}</span>}
                </button>
              )
            })}
          </>
        )}

        {!collapsed && (
          <ChatSessionsList
            activeSessionId={activeSessionId}
            busyIds={busySessions}
            onOpenSession={onOpenSession}
            onDeleted={(id) => {
              // R83: la barra clásica limpia el estado por id igual que el
              // panel lateral (ChatsSidePanel), no solo el cambio de chat.
              onSessionDeleted?.(id)
              if (id === activeSessionId) onNewChat?.()
            }}
          />
        )}
      </nav>

      <ConnectionButtons page={page} collapsed={collapsed} onNavigate={onNavigate} canSpark={canSpark} />

      <nav className="secondary-nav" aria-label="Biblioteca">
        <button className={page === 'library' ? 'active' : ''} onClick={() => onNavigate('library')} title="Biblioteca" aria-label="Biblioteca">
          <span className="nav-ico"><Library size={18} /></span>{!collapsed && <span>Biblioteca</span>}
        </button>
      </nav>

      <button className="profile-card" onClick={onOpenSettings} type="button" title="Abrir Ajustes">
        <span
          className="avatar"
          style={profile.photo
            ? { background: `center / cover url(${profile.photo})`, color: 'transparent' }
            : { background: profile.color, color: '#fff' }}
        >
          {!profile.photo && initial}
        </span>
        {!collapsed && (
          <>
            <span><strong>{profile.name || 'Usuario'}</strong><small>Entorno local</small></span>
            <ChevronRight size={16} />
          </>
        )}
      </button>
    </aside>
  )
}

function snapEdgeFromPoint(x: number, y: number, width: number, height: number): GlanceDockEdge | null {
  const zone = Math.max(72, Math.min(width, height) * 0.18)
  const midX = width / 2
  const midY = height / 2
  const midBandX = width * 0.28
  const midBandY = height * 0.28
  const candidates: Array<{ edge: GlanceDockEdge; score: number }> = []
  if (y <= zone && Math.abs(x - midX) <= midBandX) {
    candidates.push({ edge: 'top', score: y + Math.abs(x - midX) * 0.15 })
  }
  if (y >= height - zone && Math.abs(x - midX) <= midBandX) {
    candidates.push({ edge: 'bottom', score: (height - y) + Math.abs(x - midX) * 0.15 })
  }
  if (x <= zone && Math.abs(y - midY) <= midBandY) {
    candidates.push({ edge: 'left', score: x + Math.abs(y - midY) * 0.15 })
  }
  if (x >= width - zone && Math.abs(y - midY) <= midBandY) {
    candidates.push({ edge: 'right', score: (width - x) + Math.abs(y - midY) * 0.15 })
  }
  if (!candidates.length) return null
  candidates.sort((a, b) => a.score - b.score)
  return candidates[0].edge
}

function GlanceTopbar({
  page,
  onNavigate,
  profile,
  onOpenSettings,
  onOpenUpdates,
  update,
  favorites,
  chatsPanelOpen,
  onToggleChatsPanel,
  glanceDockDrag,
  glanceDock,
  onGlanceDockChange,
  generating = false,
  onNewChat,
  showChatLogs,
  canSpark,
}: {
  page: Page
  onNavigate: (page: Page) => void
  profile: UserProfile
  onOpenSettings: () => void
  onOpenUpdates: () => void
  update: TopbarUpdate | null
  favorites: SidebarFavorite[]
  chatsPanelOpen: boolean
  onToggleChatsPanel: () => void
  glanceDockDrag: boolean
  glanceDock: GlanceDockEdge
  onGlanceDockChange: (edge: GlanceDockEdge) => void
  generating?: boolean
  onNewChat?: () => void
  showChatLogs: boolean
  canSpark: boolean
}) {
  const [dragging, setDragging] = useState(false)
  const [dragPos, setDragPos] = useState<{ x: number; y: number } | null>(null)
  const [hoverEdge, setHoverEdge] = useState<GlanceDockEdge | null>(null)
  const pillRef = useRef<HTMLDivElement>(null)
  const [pillTight, setPillTight] = useState(false)
  const pillTightRef = useRef(false)
  const dragOffset = useRef({ x: 0, y: 0 })
  const pendingDrag = useRef<{ x: number; y: number; pointerId: number } | null>(null)
  const dragMoved = useRef(false)
  const initial = (profile.name || 'E').trim().charAt(0).toUpperCase() || 'E'
  const updateAvailable = Boolean(update?.available)
  const pageFavorites = favorites.filter((item) => (
    item.kind === 'page'
    && item.page
    && glanceFavoriteToolIds.has(item.id)
    && glanceFavoritePages.has(item.page)
  ))
  const primaryNav = navigation.filter((item) => item.id === 'home')
  const secondaryNav = navigation.filter((item) => item.id !== 'home')
  const dockTop = glanceDock === 'top'

  useEffect(() => {
    if (!glanceDockDrag) {
      pendingDrag.current = null
      dragMoved.current = false
      setDragging(false)
      setDragPos(null)
      setHoverEdge(null)
    }
  }, [glanceDockDrag])

  useEffect(() => {
    const onMove = (event: PointerEvent) => {
      const pending = pendingDrag.current
      if (!pending || pending.pointerId !== event.pointerId) return
      const dx = event.clientX - pending.x
      const dy = event.clientY - pending.y
      if (!dragging) {
        if (Math.hypot(dx, dy) < 7) return
        dragMoved.current = true
        setDragging(true)
      }
      setDragPos({
        x: event.clientX - dragOffset.current.x,
        y: event.clientY - dragOffset.current.y,
      })
      setHoverEdge(snapEdgeFromPoint(event.clientX, event.clientY, window.innerWidth, window.innerHeight))
    }
    const onUp = (event: PointerEvent) => {
      const pending = pendingDrag.current
      if (!pending || pending.pointerId !== event.pointerId) return
      const wasDragging = dragMoved.current
      if (wasDragging) {
        const edge = snapEdgeFromPoint(event.clientX, event.clientY, window.innerWidth, window.innerHeight)
        if (edge) onGlanceDockChange(edge)
      }
      pendingDrag.current = null
      setDragging(false)
      setDragPos(null)
      setHoverEdge(null)
      window.setTimeout(() => { dragMoved.current = false }, 0)
    }
    window.addEventListener('pointermove', onMove)
    window.addEventListener('pointerup', onUp)
    window.addEventListener('pointercancel', onUp)
    return () => {
      window.removeEventListener('pointermove', onMove)
      window.removeEventListener('pointerup', onUp)
      window.removeEventListener('pointercancel', onUp)
    }
  }, [dragging, onGlanceDockChange])

  // La pastilla se aprieta sola cuando no caben todos los nombres: así ni Spark
  // SSH ni GitHub se salen de la ventana. Al recuperar sitio vuelve a abrirse,
  // con margen (28 px) y recordando cuánto medía para que no parpadee.
  useEffect(() => {
    const pill = pillRef.current
    if (!pill) return undefined
    let natural = 0
    const measure = () => {
      const room = pill.clientWidth
      const content = pill.scrollWidth
      if (!pillTightRef.current) natural = Math.max(natural, content)
      if (content > room + 2) {
        if (!pillTightRef.current) {
          pillTightRef.current = true
          setPillTight(true)
        }
        return
      }
      if (pillTightRef.current && natural > 0 && room >= natural + 28) {
        natural = 0
        pillTightRef.current = false
        setPillTight(false)
      }
    }
    measure()
    const resize = new ResizeObserver(measure)
    resize.observe(pill)
    const mutation = new MutationObserver(measure)
    mutation.observe(pill, { childList: true, subtree: true, characterData: true })
    return () => {
      resize.disconnect()
      mutation.disconnect()
    }
  }, [])

  const beginPillDrag = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (!glanceDockDrag || event.button !== 0) return
    window.getSelection()?.removeAllRanges()
    const rect = pillRef.current?.getBoundingClientRect()
    if (!rect) return
    dragMoved.current = false
    pendingDrag.current = { x: event.clientX, y: event.clientY, pointerId: event.pointerId }
    dragOffset.current = { x: event.clientX - rect.left, y: event.clientY - rect.top }
    setDragPos({ x: rect.left, y: rect.top })
  }

  const guardClick = (event: { preventDefault: () => void; stopPropagation: () => void }) => {
    if (!dragMoved.current) return false
    event.preventDefault()
    event.stopPropagation()
    return true
  }

  const renderNavButton = (item: (typeof navigation)[number]) => {
    const Icon = item.icon
    return (
      <button
        key={item.id}
        type="button"
        className={page === item.id ? 'active' : ''}
        data-label={item.label}
        aria-label={item.label}
        onClick={(event) => {
          if (guardClick(event)) return
          if (item.id === 'home') onNewChat?.()
          else onNavigate(item.id)
        }}
      >
        <Icon size={15} />
        <span className="btn-label">{item.label}</span>
      </button>
    )
  }

  const chromeBrand = (
    <div className="window-brand-row">
      <button
        type="button"
        className="window-brand"
        onClick={() => onNavigate('home')}
        data-tip-edge="start"
        aria-label="Estarus"
      >
        <strong>Estarus</strong>
        <small>v{APP_VERSION}</small>
      </button>
      {/* Único aviso de actualización: píldora junto a la marca, solo cuando
          hay versión nueva; al pulsarla se abre el modal de actualización. */}
      {updateAvailable && (
        <button
          type="button"
          className="brand-update-pill"
          onClick={onOpenUpdates}
          data-tip-edge="start"
          title="Actualizar Estarus"
          aria-label="Actualizar Estarus"
        >
          Actualizar
        </button>
      )}
    </div>
  )

  const pill = (
    <div
      ref={pillRef}
      className={`glance-pill ${glanceDockDrag ? 'dock-movable' : ''} ${dragging ? 'dragging' : ''} ${pillTight ? 'is-tight' : ''}`}
      onPointerDown={beginPillDrag}
      style={dragging && dragPos ? {
        position: 'fixed',
        left: dragPos.x,
        top: dragPos.y,
        zIndex: 80,
        margin: 0,
        justifySelf: 'auto',
        pointerEvents: 'none',
      } : undefined}
    >
      {/* Par unido: el «+» de siempre y la puerta de Chats, abrazados por el
          mismo óvalo redondo — cada botón centrado en su sitio. */}
      <div className="pill-duo">
        {primaryNav.map(renderNavButton)}
        <button
          type="button"
          className={chatsPanelOpen ? 'active' : ''}
          aria-expanded={chatsPanelOpen}
          aria-pressed={chatsPanelOpen}
          data-label="Chats"
          aria-label={chatsPanelOpen ? 'Ocultar panel de chats' : 'Mostrar panel de chats'}
          onClick={(event) => {
            if (guardClick(event)) return
            onToggleChatsPanel()
          }}
        >
          {chatsPanelOpen ? <PanelLeftClose size={15} /> : <PanelLeftOpen size={15} />}
          <span className="btn-label">Chats</span>
        </button>
      </div>
      {secondaryNav.map(renderNavButton)}
      {showChatLogs && (
        <button
          type="button"
          className={page === 'logs' ? 'active' : ''}
          onClick={(event) => {
            if (guardClick(event)) return
            onNavigate('logs')
          }}
          data-label="Logs"
          aria-label="Logs"
        >
          <ScrollText size={15} />
          <span className="btn-label">Logs</span>
        </button>
      )}
      {pageFavorites.map((item) => {
        const meta = item.page ? toolMeta[item.page] : null
        const Icon = meta?.icon || Star
        const favPage = item.page as Page
        return (
          <button
            key={item.id}
            type="button"
            // S1: los favoritos se normalizan al leerlos (favorites.ts) — sin
            // comparaciones dobles contra la página legada `bench`.
            className={`glance-fav-btn ${page === favPage ? 'active' : ''}`}
            aria-label={item.label}
            onClick={(event) => {
              if (guardClick(event)) return
              onNavigate(favPage)
            }}
          >
            <Icon size={15} />
          </button>
        )
      })}
      <button
        type="button"
        className={page === 'library' ? 'active' : ''}
        data-label="Biblioteca"
        aria-label="Biblioteca"
        onClick={(event) => {
          if (guardClick(event)) return
          onNavigate('library')
        }}
      >
        <Library size={15} />
        <span className="btn-label">Biblioteca</span>
      </button>
      <GlanceConnectionButtons page={page} onNavigate={onNavigate} guardClick={guardClick} canSpark={canSpark} />
      <button
        type="button"
        className={`glance-avatar glance-settings-btn ${page === 'settings' ? 'active' : ''}`}
        onClick={(event) => {
          if (guardClick(event)) return
          onOpenSettings()
        }}
        data-tip-edge="end"
        aria-label="Ajustes"
      >
        <span
          className="avatar"
          style={profile.photo
            ? { background: `center / cover url(${profile.photo})`, color: 'transparent' }
            : { background: profile.color, color: '#fff' }}
        >
          {!profile.photo && initial}
        </span>
      </button>
    </div>
  )

  return (
    <>
      {dragging && (
        <div className="glance-snap-overlay" aria-hidden>
          {(['top', 'bottom', 'left', 'right'] as GlanceDockEdge[]).map((edge) => (
            <div key={edge} className={`glance-snap-zone ${edge} ${hoverEdge === edge ? 'hot' : ''}`} />
          ))}
        </div>
      )}
      {dockTop ? (
        <WindowChrome
          brand={chromeBrand}
          center={pill}
          className="glance-chrome-top"
          generating={generating}
        />
      ) : (
        <>
          <WindowChrome
            brand={chromeBrand}
            generating={generating}
          />
          <header className={`glance-topbar glance-pill-bar glance-dock-${glanceDock}`}>
            {pill}
          </header>
        </>
      )}
    </>
  )
}

// S2: los renombres viven en core/legacyPages.ts (tabla única compartida con
// NewWorkspace); aquí solo se añaden el redireccionamiento especial de
// «automations» y el chequeo contra las páginas actuales.
function mapLegacyPage(value: string): Page | null {
  if (value === 'automations') return 'settings'
  const legacy = normalizeLegacyPage(value)
  if (legacy) return legacy as Page
  if (value in pageTitles) return value as Page
  return null
}

function readGlanceDock(): GlanceDockEdge {
  const saved = localStorage.getItem('estarus_glance_dock')
  if (saved === 'top' || saved === 'bottom' || saved === 'left' || saved === 'right') return saved
  return 'top'
}

export default function App() {
  const [page, setPage] = useState<Page>('home')
  // De donde venimos, para el segundo clic sobre un boton de seccion (toggle).
  const previousPageRef = useRef<Page>('home')
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false)
  const [settingsTab, setSettingsTab] = useState<SettingsTab>('appearance')
  const [updateStatus, setUpdateStatus] = useState<TopbarUpdate | null>(null)
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null)
  const [updateModalOpen, setUpdateModalOpen] = useState(false)
  const [updateModalInfo, setUpdateModalInfo] = useState<UpdateInfo | null>(null)
  const [updateModalAuto, setUpdateModalAuto] = useState(false)
  const [focusProjectId, setFocusProjectId] = useState('')
  const [resumeSessionId, setResumeSessionId] = useState('')
  const [resumeWorkingDir, setResumeWorkingDir] = useState('')
  const [resumeNonce, setResumeNonce] = useState(0)
  const [activeChatId, setActiveChatId] = useState('')
  const activeChatIdRef = useRef('')
  const [nuevoResetToken, setNuevoResetToken] = useState(0)
  const [chatsPanelOpen, setChatsPanelOpen] = useState(false)
  const [coworkBusy, setCoworkBusy] = useState(false)
  // Sesiones con turno en curso (cowork:turn-start/turn-done): los tres
  // puntos azules del sidebar marcan «este chat está trabajando».
  const [busySessions, setBusySessions] = useState<Record<string, true>>({})
  // El «Resumen del trabajo» se guarda POR SESIÓN: cada chat tiene lo suyo y
  // cambiar de chat/ventana no muestra el resumen de un chat anterior (paridad
  // ZCode tasks-index). La llave 'global' es el bucket sin sesión.
  const [pendingPlansBySession, setPendingPlansBySession] = useState<Record<string, PendingPlanUI>>({})
  const [agentTodosBySession, setAgentTodosBySession] = useState<Record<string, TodoItem[]>>({})
  const [agentTasksBySession, setAgentTasksBySession] = useState<Record<string, Record<string, string>>>({})
  const [approvedPlansBySession, setApprovedPlansBySession] = useState<Record<string, ApprovedPlanUI>>({})
  // finishedPlansBySession marca las sesiones cuyo plan ya se ejecutó al completo
  // (cowork:turn-done sin error): el panel debe verse «Plan terminado ✓» en vez
  // de «Plan aprobado — ejecutandose» para siempre.
  const [finishedPlansBySession, setFinishedPlansBySession] = useState<Record<string, boolean>>({})
  const [workSummaryOpen, setWorkSummaryOpen] = useState(false)
  const [logsCopied, setLogsCopied] = useState(false)
  // R74: el backend puede negar una aprobación de plan (turno en curso en esa
  // sesión). El aviso es global y el optimistic update del resolve se revierte.
  const [planBlocked, setPlanBlocked] = useState<{ session_id: string; text: string } | null>(null)

  useEffect(() => {
    activeChatIdRef.current = activeChatId
  }, [activeChatId])
  const [chatsPanelWidth, setChatsPanelWidth] = useState(() => readChatsPanelWidth())
  const [profile, setProfile] = useState<UserProfile>(() => readUserProfile())
  const [favorites, setFavorites] = useState<SidebarFavorite[]>(() => readFavorites())
  const [shellLayout, setShellLayout] = useState<ShellLayout>(() => {
    const saved = localStorage.getItem('estarus_shell_layout')
    if (saved === 'classic' || saved === 'glance') return saved
    return 'glance'
  })
  const [liquidGlass, setLiquidGlass] = useState(() => localStorage.getItem('estarus_liquid_glass') === '1')
  // Cristal de la ventana (Ajustes → Pantalla). El valor real vive en el
  // backend; localStorage solo sirve para pintarlo sin esperar al arranque.
  const [windowGlass, setWindowGlass] = useState(() => readWindowGlass())
  // Modo «solo iconos» (Ajustes → Pantalla): el nombre sale al pasar el puntero.
  const [iconLabels, setIconLabels] = useState(() => readIconLabels())
  const [glanceDockDrag, setGlanceDockDrag] = useState(() => {
    const saved = localStorage.getItem('estarus_glance_dock_drag')
    if (saved === '0') return false
    if (saved === '1') return true
    return true
  })
  const [glanceDock, setGlanceDock] = useState<GlanceDockEdge>(() => readGlanceDock())
  const [textSize, setTextSize] = useState<TextSize>(() => {
    const saved = localStorage.getItem('estarus_text_size')
    return saved === 'large' || saved === 'extra-large' ? saved : 'comfortable'
  })
  const [theme, setTheme] = useState<ThemeId>(() => {
    const saved = localStorage.getItem('estarus_theme')
    if (saved === 'calma' || saved === 'grafito' || saved === 'pizarra' || saved === 'marmol' || saved === 'tinta' || saved === 'noche' || saved === 'studio' || saved === 'studio-sky') return saved
    // P4.4: el default vive en core/appearance (DEFAULT_THEME), compartido
    // con el splash — mismo tema desde el primer fotograma.
    return DEFAULT_THEME
  })
  const [chatFont, setChatFont] = useState<ChatFont>(() => {
    return localStorage.getItem('estarus_chat_font') === 'minecraft' ? 'minecraft' : 'default'
  })
  const [uiScale, setUiScale] = useState<UiScale>(() => {
    const saved = localStorage.getItem('estarus_ui_scale')
    return saved === '0.92' || saved === '1.08' ? saved : '1'
  })
  const [radiusScale, setRadiusScale] = useState<RadiusScale>(() => {
    const saved = localStorage.getItem('estarus_radius')
    return saved === '8' || saved === '16' ? saved : '12'
  })
  const [bootSplash, setBootSplash] = useState(true)
  const [bootLocalAI, setBootLocalAI] = useState<HubAIState | null>(null)
  // El asiento local es siempre admin (AccountStore.Start): arrancar en
  // 'admin' evita que un bridge lento o caído oculte páginas al primer pintado.
  const [entitlements, setEntitlements] = useState<EntitlementsSnapshot>({ role: 'admin', features: [] })
  const [showChatLogs, setShowChatLogs] = useState(() => readAdminPrefs().showChatLogs)
  const title = useMemo(() => pageTitles[page], [page])
  const isGlance = shellLayout === 'glance'
  const allowedFavorites = useMemo(
    () => favorites.filter((item) => {
      if (item.kind !== 'page' || !item.page) return true
      const mapped = mapLegacyPage(item.page)
      if (!mapped) return true
      return canAccessPage(mapped, entitlements)
    }),
    [favorites, entitlements],
  )

  useEffect(() => {
    document.documentElement.dataset.textSize = textSize
    localStorage.setItem('estarus_text_size', textSize)
  }, [textSize])

  useEffect(() => {
    document.documentElement.dataset.theme = theme
    localStorage.setItem('estarus_theme', theme)
  }, [theme])

  useEffect(() => {
    document.documentElement.dataset.chatFont = chatFont
    localStorage.setItem('estarus_chat_font', chatFont)
  }, [chatFont])

  useEffect(() => {
    document.documentElement.style.setProperty('--ui-scale', uiScale)
    localStorage.setItem('estarus_ui_scale', uiScale)
  }, [uiScale])

  useEffect(() => {
    document.documentElement.style.setProperty('--radius-base', `${radiusScale}px`)
    localStorage.setItem('estarus_radius', radiusScale)
  }, [radiusScale])

  useEffect(() => {
    document.documentElement.dataset.shell = shellLayout
    localStorage.setItem('estarus_shell_layout', shellLayout)
    if (shellLayout !== 'glance') {
      if (liquidGlass) setLiquidGlass(false)
      if (glanceDockDrag) setGlanceDockDrag(false)
      setChatsPanelOpen(false)
    }
  }, [shellLayout])

  useEffect(() => {
    const enabled = liquidGlass && shellLayout === 'glance'
    document.documentElement.dataset.glass = enabled ? 'liquid' : 'off'
    localStorage.setItem('estarus_liquid_glass', enabled ? '1' : '0')
  }, [liquidGlass, shellLayout])

  // Cristal: al abrir se pregunta al backend (él decide si la ventana nace
  // translúcida) y cualquier cambio se guarda allí para el siguiente arranque.
  useEffect(() => {
    applyWindowGlass(windowGlass)
  }, [windowGlass])

  // Modo «solo iconos»: se aplica y se recuerda en el navegador.
  useEffect(() => {
    saveIconLabels(iconLabels)
  }, [iconLabels])

  useEffect(() => {
    let alive = true
    void fetchWindowGlass()
      .then((on) => {
        if (alive) setWindowGlass(on)
      })
      .catch(() => undefined)
    return () => {
      alive = false
    }
  }, [])

  useEffect(() => {
    const enabled = glanceDockDrag && shellLayout === 'glance'
    localStorage.setItem('estarus_glance_dock_drag', enabled ? '1' : '0')
    if (!enabled && glanceDockDrag) setGlanceDockDrag(false)
  }, [glanceDockDrag, shellLayout])

  useEffect(() => {
    localStorage.setItem('estarus_glance_dock', glanceDock)
    document.documentElement.dataset.glanceDock = glanceDock
  }, [glanceDock])

  useEffect(() => {
    const refreshEntitlements = () => {
      appBridge()?.GetEntitlements?.().then((next) => {
        if (next) setEntitlements({ role: next.role || 'admin', features: next.features || [] })
      }).catch(() => undefined)
    }
    // Comprobación de canal compartida entre el arranque, el intervalo en
    // segundo plano y el reencfo de ventana. Antes vivía solo del arranque,
    // así que una versión nueva publicada con la app abierta no se conocía
    // hasta el próximo cierre. El ciclo vive en core/updatePoll.ts.
    const checkUpdates = () =>
      checkForUpdate()
        .then((info) => {
          setUpdateStatus(info
            ? { available: true, latest_version: info.version, notes: info.notes }
            : { available: false, latest_version: '', notes: '' })
          setUpdateInfo(info)
        })
        .catch(() => undefined)
    checkUpdates()
    // El update al abrir: con el interruptor ON (Ajustes), se comprueba, se
    // descarga y se instala solo — el modal enseña el progreso y reinicia.
    if (isAutoUpdateEnabled()) {
      checkForUpdate()
        .then((info) => {
          if (!info) return
          setUpdateStatus({ available: true, latest_version: info.version, notes: info.notes })
          setUpdateInfo(info)
          setUpdateModalInfo(info)
          setUpdateModalAuto(true)
          setUpdateModalOpen(true)
        })
        .catch(() => undefined)
    }
    refreshEntitlements()
    window.addEventListener('estarus-entitlements', refreshEntitlements)
    // P2.2: el asiento consulta sus features en vivo — el admin marca una
    // herramienta en Centralita y el cliente la ve en ≤60 s sin reiniciar
    // (Herramientas ofrecerá entonces la descarga del módulo).
    const seatPoll = window.setInterval(refreshEntitlements, 60000)
    const stopUpdatePoller = startUpdatePoller({
      check: () => checkForUpdate(),
      now: () => Date.now(),
      every: (tick, ms) => window.setInterval(tick, ms),
      stopInterval: (id) => window.clearInterval(id),
      onRefocus: onWindowRefocus,
    })
    // Ajustes → «Buscar actualizaciones» abre el mismo modal de update.
    const onOpenUpdates = (event: Event) => {
      const detail = (event as CustomEvent<UpdateInfo>).detail
      if (!detail) return
      setUpdateInfo(detail)
      setUpdateStatus({ available: true, latest_version: detail.version, notes: detail.notes })
      setUpdateModalInfo(detail)
      setUpdateModalAuto(false)
      setUpdateModalOpen(true)
    }
    window.addEventListener('estarus-open-updates', onOpenUpdates)
    return () => {
      window.removeEventListener('estarus-entitlements', refreshEntitlements)
      window.removeEventListener('estarus-open-updates', onOpenUpdates)
      window.clearInterval(seatPoll)
      stopUpdatePoller()
    }
  }, [])

  useEffect(() => {
    const refreshAdminPrefs = () => {
      setShowChatLogs(readAdminPrefs().showChatLogs)
    }
    refreshAdminPrefs()
    window.addEventListener('estarus-admin-prefs', refreshAdminPrefs)
    return () => window.removeEventListener('estarus-admin-prefs', refreshAdminPrefs)
  }, [])

  useEffect(() => {
    const runtime = appRuntime()
    const offStart = runtime?.EventsOn?.('cowork:turn-start', (payload) => {
      setCoworkBusy(true)
      // Mapa POR SESIÓN para los puntos azules del sidebar: cada chat marca
      // «está trabajando» solo mientras su turno corre.
      const record = (payload || {}) as Record<string, unknown>
      const session_id = String(record.session_id || '')
      if (session_id) setBusySessions((prev) => ({ ...prev, [session_id]: true }))
    })
    const offDone = runtime?.EventsOn?.('cowork:turn-done', (payload) => {
      setCoworkBusy(false)
      // El turno terminó: si la sesión tenía un plan aprobado y NO hubo error,
      // la ejecución del plan se completó — el panel debe verse «Plan terminado».
      const record = (payload || {}) as Record<string, unknown>
      const session_id = String(record.session_id || '')
      if (session_id) {
        setBusySessions((prev) => {
          if (!(session_id in prev)) return prev
          const next = { ...prev }
          delete next[session_id]
          return next
        })
      } else {
        // Turn-done sin sesión: la generación es global (un solo slot), así que
        // sin session_id no sabemos de quién era — limpiamos todos los puntos.
        setBusySessions((prev) => (Object.keys(prev).length ? {} : prev))
      }
      const err = String(record.error || '')
      if (session_id && !err) {
        setFinishedPlansBySession((prev) => ({ ...prev, [session_id]: true }))
      }
    })
    // Cada evento trae session_id (emitTurnEvent lo adjunta): agrupar por sesión
    // evita que el resumen de un chat anterior pise el del chat activo.
    const offPlan = runtime?.EventsOn?.('agent:plan-approval', (payload) => {
      const record = (payload || {}) as Record<string, unknown>
      const session_id = String(record.session_id || '')
      if (!session_id) return
      // Un plan NUEVO empieza: el plan anterior ya no está «ejecutandose»; el
      // panel debe verse la propuesta pendente, no el plan viejo (paridad ZCode:
      // cada plan mode vuelve a proponer con tarjeta de aprobación).
      setApprovedPlansBySession((prev) => {
        if (!prev[session_id]) return prev
        const next = { ...prev }
        delete next[session_id]
        return next
      })
      setFinishedPlansBySession((prev) => ({ ...prev, [session_id]: false }))
      setPendingPlansBySession((prev) => ({
        ...prev,
        [session_id]: {
          session_id,
          turn_id: String(record.turn_id || ''),
          plan: normalizePlanProposal(record.plan),
        },
      }))
      // El panel NO se abiere mientras el plan está PENDIENTE (el plan ya se
      // ve inline en el chat); se abrirá al aprobar (resolvePlan) o cuando
      // comience la ejecución (todos/tareas).
    })
    // R74: el backend negaa la aprobación (turno en curso en esa sesión). La
    // propuesta sigue pendiente: se recobra la tarjeta (la misma consulta que
    // el backfill) y se avisa al usuario en lugar de fingir «aprobado».
    const offPlanBlocked = runtime?.EventsOn?.('agent:plan-blocked', (payload) => {
      const record = (payload || {}) as Record<string, unknown>
      const session_id = String(record.session_id || '')
      if (!session_id) return
      const text = String(record.message || 'La aprobación del plan no se ejecutó.')
      setPlanBlocked({ session_id, text })
      void appBridge()?.GetPendingPlan?.(session_id)
        .then((state) => {
          if (!state) return
          setPendingPlansBySession((prev) => ({
            ...prev,
            [session_id]: {
              session_id,
              turn_id: String(state.turn_id || ''),
              plan: normalizePlanProposal(state.plan),
            },
          }))
        })
        .catch(() => undefined)
      setApprovedPlansBySession((prev) => {
        if (!prev[session_id]) return prev
        const next = { ...prev }
        delete next[session_id]
        return next
      })
    })
    const offTodos = runtime?.EventsOn?.('ai:todo', (payload) => {
      const record = (payload as unknown as Record<string, unknown>) ?? {}
      const session_id = String(record.session_id || 'global')
      const rawItems = Array.isArray(record.items) ? record.items : []
      const items = rawItems.map((item) => {
        const it = (item || {}) as Record<string, unknown>
        return { content: String(it.content || ''), status: String(it.status || 'pending'), priority: String(it.priority || '') }
      })
      setAgentTodosBySession((prev) => ({ ...prev, [session_id]: items }))
      // Los todos por sí solos NO abren el panel: el «Resumen del trabajo»
      // solo existe cuando hay plan (pendiente o aprobado en ejecución).
    })
    const offTask = runtime?.EventsOn?.('ai:task', (payload) => {
      const record = (payload || {}) as Record<string, unknown>
      const id = String(record.id || '')
      if (!id) return
      const session_id = String(record.session_id || 'global')
      setAgentTasksBySession((prev) => ({
        ...prev,
        [session_id]: { ...(prev[session_id] || {}), [id]: String(record.status || 'running') },
      }))
      // Igual que los todos: una tarea en segundo plano no abre el panel.
    })
    void appBridge()?.IsCoworkGenerating?.()
      .then((busy) => { if (busy) setCoworkBusy(true) })
      .catch(() => undefined)
    return () => {
      offStart?.()
      offDone?.()
      offPlan?.()
      offPlanBlocked?.()
      offTodos?.()
      offTask?.()
    }
  }, [])

  // Fuente de verdad POR CONSULTA de la tarjeta del plan: aunque el evento
  // agent:plan-approval se pierda (turno en background, reinicio), mientras
  // haya un turno activo consultamos GetPendingPlan de la sesión activa y
  // restauramos la propuesta pendiente — el modo plan nunca queda «pensandose»
  // sin tarjeta de aprobación (paridad ZCode, frino de 24 h acotado).
  useEffect(() => {
    let disposed = false
    let timer = 0
    const pollOnce = () => {
      const target = activeChatIdRef.current || ''
      if (!target) return
      void appBridge()?.GetPendingPlan?.(target)
        .then((state) => {
          if (disposed || !state) return
          setPendingPlansBySession((prev) => {
            if (prev[target]) return prev // ya la tenemos: nada a do.
            return {
              ...prev,
              [target]: {
                session_id: state.session_id || target,
                turn_id: String(state.turn_id || ''),
                plan: normalizePlanProposal(state.plan),
              },
            }
          })
          // Una propuesta nueva también reseta el plan anterior (via consulta).
          setApprovedPlansBySession((prev) => {
            if (!prev[target]) return prev
            const next = { ...prev }
            delete next[target]
            return next
          })
          setFinishedPlansBySession((prev) => ({ ...prev, [target]: false }))
        })
        .catch(() => undefined)
    }
    pollOnce()
    if (!coworkBusy) {
      return () => { disposed = true }
    }
    timer = window.setInterval(pollOnce, 3000)
    return () => { disposed = true; window.clearInterval(timer) }
  }, [coworkBusy])

  // Restaura plan(s) pendiente(s) tras reiniciar Estarus, cada uno al suyo
  // bucket de sesión: el resumen no se resucita del chat anterior.
  useEffect(() => {
    let cancelled = false
    void appBridge()?.PendingPlanStates?.()
      .then((states) => {
        if (cancelled || !Array.isArray(states) || states.length === 0) return
        setPendingPlansBySession((prev) => {
          const next = { ...prev }
          for (const st of states) {
            const session_id = String(st.session_id || 'global')
            next[session_id] = {
              session_id,
              turn_id: String(st.turn_id || ''),
              plan: normalizePlanProposal(st.plan),
            }
          }
          return next
        })
        // Un plan RESTAURADO sigue PENDIENTE: el panel no se abre solo
        // (primera regla 0.0.76); se abir al aprobar o cuando corra la
        // ejecución (todos/tareas).
      })
      .catch(() => undefined)
    return () => { cancelled = true }
  }, [])

  // Al cambiar de chat/ventana restauramos la checklist de la sesión, pero el
  // panel solo se reabre si ESE chat tiene un plan (pendiente o aprobado en
  // ejecución): sin plan no hay «Resumen del trabajo» que mostrar.
  useEffect(() => {
    const id = activeChatId
    if (!id) return
    void appBridge()?.ListSessionTodos?.(id)
      .then((items) => {
        if (!Array.isArray(items)) return
        setAgentTodosBySession((prev) => {
          if (prev[id] && prev[id].length > 0) return prev
          return { ...prev, [id]: items as TodoItem[] }
        })
      })
      .catch(() => undefined)
    const pendido = pendingPlansBySession[id]
    const aprobado = approvedPlansBySession[id]
    if (pendido || aprobado) {
      setWorkSummaryOpen(true)
    }
  }, [activeChatId])

  useEffect(() => {
    if (!canAccessPage(page, entitlements)) setPage('tools')
  }, [page, entitlements])

  useEffect(() => {
    if (page !== 'logs') return
    if (entitlements.role !== 'admin' || !showChatLogs) setPage('home')
  }, [page, entitlements.role, showChatLogs])

  useEffect(() => {
    if (page === 'projects') {
      const pending = sessionStorage.getItem('estarus_focus_project')
      if (pending) {
        sessionStorage.removeItem('estarus_focus_project')
        setFocusProjectId(pending)
      }
    }
  }, [page])

  useEffect(() => {
    const onStorage = () => setFavorites(readFavorites())
    window.addEventListener('storage', onStorage)
    window.addEventListener('estarus-favorites', onStorage)
    return () => {
      window.removeEventListener('storage', onStorage)
      window.removeEventListener('estarus-favorites', onStorage)
    }
  }, [])

  const goHomeFresh = () => {
    setPage('home')
    setResumeSessionId('')
    setResumeWorkingDir('')
    setActiveChatId('')
    setNuevoResetToken((value) => value + 1)
    setWorkSummaryOpen(false)
  }

  const openConversation = (sessionId: string, workingDir = '') => {
    const id = sessionId.trim()
    if (!id) return
    setActiveChatId(id)
    setResumeSessionId(id)
    setResumeWorkingDir(workingDir)
    setResumeNonce((value) => value + 1)
    setPage('home')
  }

  const openUpdates = () => {
    if (updateInfo) {
      setUpdateModalInfo(updateInfo)
      setUpdateModalAuto(false)
      setUpdateModalOpen(true)
      return
    }
    // Sin comprobación previa (o la última dio «al día»): mirar el canal ahora.
    checkForUpdate()
      .then((info) => {
        setUpdateStatus(info
          ? { available: true, latest_version: info.version, notes: info.notes }
          : { available: false, latest_version: '', notes: '' })
        setUpdateInfo(info)
        if (info) {
          setUpdateModalInfo(info)
          setUpdateModalAuto(false)
          setUpdateModalOpen(true)
        } else {
          setSettingsTab('connections')
          setPage('settings')
        }
      })
      .catch(() => {
        setSettingsTab('connections')
        setPage('settings')
      })
  }

  const openSettings = () => {
    setSettingsTab('profile')
    setPage('settings')
  }

  const navigateFromWorkspace = (target: string) => {
    if (target === 'automations') {
      setSettingsTab('automations')
      setPage('settings')
      return
    }
    const mapped = mapLegacyPage(target)
    if (mapped) setPage(mapped)
  }

  const onSidebarNavigate = (next: Page) => {
    if (!canAccessPage(next, entitlements)) {
      setPage('tools')
      return
    }
    if (next === 'home') {
      previousPageRef.current = 'home'
      setPage('home')
      return
    }
    // Segundo clic sobre la misma seccion: volver a donde estabas (el chat).
    if (page === next) {
      setPage(previousPageRef.current === next ? 'home' : previousPageRef.current)
      return
    }
    previousPageRef.current = page
    setPage(next)
  }

  const toggleChatsPanel = () => setChatsPanelOpen((value) => !value)

  // El «Resumen del trabajo» SOLO existe cuando hay PLAN en la sesión
  // (pendiente de aprobación o aprobado y en ejecución): un chat nuevo o una
  // sesión sin plan no pintan ni el panel ni su botón de reapertura. Sigue
  // vivo únicamente dentro de la vista del chat (page === 'home').
  const hasSessionContent = (id: string) => {
    if (!id) return false
    return Boolean(pendingPlansBySession[id]) || Boolean(approvedPlansBySession[id])
  }
  // R46: el foco del resumen es el CHAT ACTUAL, sin respaldo. Antes caía a
  // `lastWorkSession` (nunca se reseteaba al cambiar de conversación), así
  // que al abrir un chat sin plan el panel lateral seguía enseñando el plan
  // de otro. Si el chat de ahora no tiene plan, el panel no existe.
  const focusSessionID = hasSessionContent(activeChatId || '') ? (activeChatId || '') : ''
  const activePlan = focusSessionID ? pendingPlansBySession[focusSessionID] || null : null
  const activeApprovedPlan = focusSessionID ? approvedPlansBySession[focusSessionID] || null : null
  const activeTodos = focusSessionID ? agentTodosBySession[focusSessionID] || [] : []
  const activeTasks = focusSessionID ? agentTasksBySession[focusSessionID] || {} : {}
  const showWorkSummary = page === 'home' && (Boolean(activePlan) || Boolean(activeApprovedPlan))

  // R74: el aviso de aprobación bloqueada se apaga solo (10 s) y cada nueva
  // resolución del plan lo limpia.
  useEffect(() => {
    if (!planBlocked) return
    const timer = window.setTimeout(() => setPlanBlocked(null), 10000)
    return () => window.clearTimeout(timer)
  }, [planBlocked])

  const planResolveBusyRef = useRef(false)
  // R83: borrar un chat (barra clásica o panel) limpia TODO su estado por id:
  // la vista guardada del chat, los tres puntos de «trabajando», la tarjeta
  // del plan (pendiente y aprobada) y su marca de «terminado».
  const cleanupDeletedSession = (id: string) => {
    if (!id) return
    forgetChatViewState(id)
    setBusySessions((prev) => {
      if (!prev[id]) return prev
      const next = { ...prev }
      delete next[id]
      return next
    })
    setPendingPlansBySession((prev) => {
      if (!prev[id]) return prev
      const next = { ...prev }
      delete next[id]
      return next
    })
    setApprovedPlansBySession((prev) => {
      if (!prev[id]) return prev
      const next = { ...prev }
      delete next[id]
      return next
    })
    setFinishedPlansBySession((prev) => {
      if (!(id in prev)) return prev
      const next = { ...prev }
      delete next[id]
      return next
    })
  }
  const resolvePlan = (approve: boolean) => {
    if (!activePlan || planResolveBusyRef.current) return
    const { session_id, turn_id, plan } = activePlan
    setPlanBlocked(null)
    // Lock de in-flight: un doble clic rápido Aprobar→Rechazar no debe emitir
    // las dos resoluciones (el backend ignora la segunda, pero el panel ya
    // cambió dos veces).
    planResolveBusyRef.current = true
    setPendingPlansBySession((prev) => {
      const next = { ...prev }
      delete next[session_id]
      return next
    })
    if (approve) {
      // El plan aprobado se CONSERVA como «resumen del trabajo» en el panel
      // superior derecho: ya no está pendiente, pero su contenido (objetivo,
      // pasos, archivos) fija visible en la sesión mientras se ejecuta
      // (paridad ZCode: após aprobar, el resumen del plan queda arriba).
      setApprovedPlansBySession((prev) => ({
        ...prev,
        [session_id]: { session_id, plan, approved_at: new Date().toISOString() },
      }))
      // Plan aprobado y en ejecución: ya no cuenta como «terminado» (aún corre).
      setFinishedPlansBySession((prev) => ({ ...prev, [session_id]: false }))
      setWorkSummaryOpen(true)
    }
    void appBridge()
      ?.ResolveAgentPlanApproval?.(session_id, turn_id, approve)
      .catch(() => undefined)
      .finally(() => {
        planResolveBusyRef.current = false
      })
  }

  const copySessionLogs = async () => {
    const target = focusSessionID || (activeChatId || '')
    if (!target) return
    try {
      // R84: el ReadSessionLog va DENTRO del try — fuera, un bridge caído
      // dejaba una rejection sin manejar y el botón mudo sin ningún aviso.
      const text = await appBridge()?.ReadSessionLog?.(target, 'txt')
      if (!text) return
      // WebView2 puede rechazar el portapapeles sin foco: mejor no marcar
      // «Copiado» que prometer un rechazo sin capturar.
      await navigator.clipboard.writeText(text)
      setLogsCopied(true)
      window.setTimeout(() => setLogsCopied(false), 2500)
    } catch {
      // Sin portapapeles disponible (o sin logs): el botón no cambia de estado.
    }
  }

  const renderPage = () => {
    const showHome = page === 'home'
    return (
      <>
        <div className={showHome ? 'page-host' : 'page-host is-hidden'} aria-hidden={!showHome}>
          <NewWorkspace
            visible={showHome}
            initialLocalAI={bootLocalAI}
            isAdmin={entitlements.role === 'admin'}
            resetToken={nuevoResetToken}
            onNavigate={navigateFromWorkspace}
            onFocusProject={(id) => setFocusProjectId(id)}
            onNewChat={goHomeFresh}
            resumeSessionId={resumeSessionId}
            resumeWorkingDir={resumeWorkingDir}
            resumeNonce={resumeNonce}
            onActiveSessionChange={setActiveChatId}
            chatsPanelOpen={chatsPanelOpen}
            onToggleChatsPanel={toggleChatsPanel}
            onResumeConsumed={() => {
              setResumeSessionId('')
              setResumeWorkingDir('')
            }}
            pendingPlan={activePlan}
            onPlanApprove={() => resolvePlan(true)}
            onPlanReject={() => resolvePlan(false)}
          />
        </div>
        {!showHome && (
          <>
            {page === 'projects' && (
              <ProjectsView
                // S2: un solo mapa de páginas legadas — navigateFromWorkspace
                // ya normaliza ai/home, lab/sparkdash, automations y bench.
                onNavigate={navigateFromWorkspace}
                focusProjectId={focusProjectId}
                onFavoritesChange={() => setFavorites(readFavorites())}
                onResumeConversation={(sessionId, workingDir) => {
                  if (workingDir) void appBridge()?.SetAgentWorkspaceRoot?.(workingDir)
                  if (sessionId) openConversation(sessionId, workingDir || '')
                  else {
                    setResumeSessionId('')
                    setResumeWorkingDir(workingDir || '')
                    setResumeNonce((value) => value + 1)
                    setPage('home')
                  }
                }}
              />
            )}
            {page === 'tools' && (
              <ToolsView
                onOpen={(next) => {
                  const mapped = mapLegacyPage(next) || (next as Page)
                  if (canAccessPage(mapped, entitlements)) setPage(mapped)
                }}
                onFavoritesChange={() => setFavorites(readFavorites())}
              />
            )}
            {page === 'leads' && canAccessPage('leads', entitlements) && <LeadsView />}
            {page === 'empleo' && canAccessPage('empleo', entitlements) && <EmpleoView />}
            {page === 'centralita' && canAccessPage('centralita', entitlements) && <CentralitaView />}
            {page === 'control' && <EstarusControlView />}
            {page === 'spark' && canAccessPage('spark', entitlements) && <SparkView />}
            {page === 'github' && canAccessPage('github', entitlements) && <GitHubView />}
            {page === 'video' && canAccessPage('video', entitlements) && <VideoStudioView onOpenLibrary={() => setPage('library')} />}
            {page === 'monitor' && canAccessPage('monitor', entitlements) && <MonitorView />}
            {page === 'usage' && canAccessPage('usage', entitlements) && <UsageView />}
            {page === 'library' && canAccessPage('library', entitlements) && <LibraryView />}
            {page === 'help' && (
              <HelpView
                // S2: mismo mapa único — HelpView navega con nombres de página
                // simples y navigateFromWorkspace hace la traducción.
                onNavigate={navigateFromWorkspace}
              />
            )}
            {page === 'logs' && entitlements.role === 'admin' && showChatLogs ? <ChatLogsView /> : null}
            {page === 'settings' && (
              <SettingsView
                textSize={textSize}
                onTextSizeChange={setTextSize}
                theme={theme}
                onThemeChange={setTheme}
                chatFont={chatFont}
                onChatFontChange={setChatFont}
                uiScale={uiScale}
                onUiScaleChange={setUiScale}
                radiusScale={radiusScale}
                onRadiusScaleChange={setRadiusScale}
                shellLayout={shellLayout}
                onShellLayoutChange={(layout) => {
                  setShellLayout(layout)
                  if (layout === 'glance' && localStorage.getItem('estarus_glance_dock_drag') !== '0') {
                    setGlanceDockDrag(true)
                  }
                }}
                liquidGlass={liquidGlass}
                onLiquidGlassChange={setLiquidGlass}
                windowGlass={windowGlass}
                onWindowGlassChange={(on) => {
                  void saveWindowGlass(on).then((saved) => setWindowGlass(saved.enabled))
                }}
                glanceDockDrag={glanceDockDrag}
                onGlanceDockDragChange={setGlanceDockDrag}
                iconLabels={iconLabels}
                onIconLabelsChange={setIconLabels}
                initialTab={settingsTab}
                onOpenConnections={(kind) => setPage(kind)}
                onProfileChange={setProfile}
              />
            )}
          </>
        )}
      </>
    )
  }

  return (
    <>
      {bootSplash && (
        <ConnectingSplash
          onDone={(boot) => {
            if (boot?.localAI) setBootLocalAI(boot.localAI)
            setBootSplash(false)
            void (async () => {
              const api = appBridge()
              if (!api) return
              try {
                let state = boot?.localAI ?? await api.GetLocalAIState?.() ?? null
                if (state?.centralita_configured) {
                  const next = await api.UseCentralitaProvider?.()
                  if (next) state = next
                } else {
                  const next = await api.GetLocalAIState?.()
                  if (next) state = next
                }
                if (state) setBootLocalAI(state)
              } catch {
                // El splash no debe bloquearse si Spark aún no responde.
              }
            })()
          }}
        />
      )}
      <div
        className={`app-shell ${isGlance ? 'shell-glance' : ''} ${isGlance && liquidGlass ? 'liquid-glass' : ''} ${isGlance && glanceDockDrag ? 'glance-dock-drag' : ''} ${isGlance ? `glance-dock-${glanceDock}` : ''} ${!isGlance && sidebarCollapsed ? 'sidebar-collapsed' : ''}`}
      >
      {!isGlance && <WindowChrome generating={coworkBusy} />}
      <UpdateModal open={updateModalOpen} onClose={() => setUpdateModalOpen(false)} info={updateModalInfo} auto={updateModalAuto} />
      {/* R72: la pregunta TOFU del host-key es global — el panel de conexiones
          solo cubría cuando estaba abierto. */}
      <HostKeyPromptModal />
      {planBlocked && (
        <div className="plan-blocked-banner" role="status">
          <span>{planBlocked.text}</span>
          <button type="button" onClick={() => setPlanBlocked(null)} aria-label="Cerrar aviso">×</button>
        </div>
      )}
      <div className="app-shell-body">
        {!isGlance && (
          <Sidebar
            page={page}
            onNavigate={onSidebarNavigate}
            collapsed={sidebarCollapsed}
            onToggle={() => setSidebarCollapsed((value) => !value)}
            profile={profile}
            onOpenSettings={openSettings}
            onOpenUpdates={openUpdates}
            updateAvailable={Boolean(updateStatus?.available)}
            favorites={allowedFavorites}
            busySessions={busySessions}
            activeSessionId={activeChatId}
            onOpenSession={(id) => openConversation(id)}
            onNewChat={goHomeFresh}
            onSessionDeleted={cleanupDeletedSession}
            showChatLogs={entitlements.role === 'admin' && showChatLogs}
            canSpark={canAccessPage('spark', entitlements)}
          />
        )}
        <div className={`app-main ${chatsPanelOpen ? 'app-main-with-chats' : ''}`}>
          {isGlance && (
            <GlanceTopbar
              page={page}
              onNavigate={onSidebarNavigate}
              profile={profile}
              onOpenSettings={openSettings}
              onOpenUpdates={openUpdates}
              update={updateStatus}
              favorites={allowedFavorites}
              chatsPanelOpen={chatsPanelOpen}
              onToggleChatsPanel={toggleChatsPanel}
              glanceDockDrag={glanceDockDrag}
              glanceDock={glanceDock}
              onGlanceDockChange={setGlanceDock}
              generating={coworkBusy}
              onNewChat={goHomeFresh}
              showChatLogs={entitlements.role === 'admin' && showChatLogs}
              canSpark={canAccessPage('spark', entitlements)}
            />
          )}
          <div
            className={`app-content-row ${chatsPanelOpen ? 'with-chats' : ''}`}
            style={chatsPanelOpen ? { ['--chats-panel-width' as string]: `${chatsPanelWidth}px` } : undefined}
          >
            <ChatsSidePanel
              open={chatsPanelOpen}
              activeSessionId={activeChatId}
              busyIds={busySessions}
              onOpenSession={(id) => openConversation(id)}
              onNewChat={goHomeFresh}
              width={chatsPanelWidth}
              onWidthChange={setChatsPanelWidth}
            />
            <main aria-label={title}>{renderPage()}</main>
          </div>
          {showWorkSummary && workSummaryOpen && (
            <WorkSummaryPanel
              pendingPlan={activePlan}
              approvedPlan={activeApprovedPlan}
              finished={focusSessionID ? Boolean(finishedPlansBySession[focusSessionID]) : undefined}
              todos={activeTodos}
              tasks={activeTasks}
              onClose={() => setWorkSummaryOpen(false)}
              onApprove={() => resolvePlan(true)}
              onReject={() => resolvePlan(false)}
              onCopyLogs={() => void copySessionLogs()}
              logsCopied={logsCopied}
            />
          )}
          {showWorkSummary && !workSummaryOpen && (
            <button type="button" className="work-summary-reopen" onClick={() => setWorkSummaryOpen(true)} aria-label="Abrir Resumen del trabajo">
              <ListChecks size={13} />
              <span>Resumen del trabajo</span>
            </button>
          )}
        </div>
      </div>
    </div>
    </>
  )
}
