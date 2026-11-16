import { useEffect, useRef, useState } from 'react'
import { Files, FolderTree, MessageSquare, Plus, Server } from 'lucide-react'
import { ChatSessionsList, invalidateChatSessionCache } from './ChatSessionsNav'
import { WorkspaceFilesPanel } from '../components/WorkspaceFilesPanel'
import { WorkspaceChangesPanel } from '../components/WorkspaceChangesPanel'
import { RemoteChangesPanel, RemoteFilesPanel } from '../components/RemoteFilesPanel'
import { forgetChatViewState } from '../core/workspace'
import {
  requestRemoteWorkshopHere,
  subscribeFilesTabOpen,
  subscribeRemoteHosts,
  subscribeRemoteWorkshopContext,
  type RemoteHostSummary,
  type RemoteWorkshopContext,
} from '../core/remote-workshop'
import '../styles/panels.css'

const MIN_WIDTH = 220
const MAX_WIDTH = 420
const DEFAULT_WIDTH = 280

type SidePanelTab = 'chats' | 'files' | 'changes'

const TAB_KEY = 'estarus_side_panel_tab'

const tabs: Array<{ id: SidePanelTab; label: string; short: string; icon: typeof MessageSquare }> = [
  { id: 'chats', label: 'Chats', short: 'Conversaciones', icon: MessageSquare },
  { id: 'files', label: 'Archivos', short: 'Carpetas del proyecto', icon: FolderTree },
  { id: 'changes', label: 'Cambios', short: 'Modificaciones del proyecto', icon: Files },
]

function readStoredTab(): SidePanelTab {
  const saved = localStorage.getItem(TAB_KEY)
  return saved === 'files' || saved === 'changes' || saved === 'chats' ? saved : 'chats'
}

export function readChatsPanelWidth() {
  const raw = Number(localStorage.getItem('estarus_chats_width') || DEFAULT_WIDTH)
  if (!Number.isFinite(raw)) return DEFAULT_WIDTH
  return Math.min(MAX_WIDTH, Math.max(MIN_WIDTH, Math.round(raw)))
}

export default function ChatsSidePanel({
  open,
  activeSessionId,
  onOpenSession,
  onNewChat,
  width,
  onWidthChange,
  busyIds,
}: {
  open: boolean
  activeSessionId?: string
  onOpenSession: (sessionId: string) => void
  onNewChat: () => void
  width: number
  onWidthChange: (width: number) => void
  busyIds?: Record<string, true>
}) {
  const [resizing, setResizing] = useState(false)
  const [tab, setTab] = useState<SidePanelTab>(() => readStoredTab())
  // Si el chat activo trabaja en un equipo SSH, Archivos y Cambios enseñan
  // ese equipo en vez del PC (el chat publica el destino al cambiarlo).
  const [remote, setRemote] = useState<RemoteWorkshopContext | null>(null)
  useEffect(() => subscribeRemoteWorkshopContext(setRemote), [])
  // Máquinas conectadas aunque el chat aún no trabaje en ninguna: el banner las
  // ofrece y «Ver archivos» abre su carpeta (conectar SSH debe enseñar la carpeta).
  const [hosts, setHosts] = useState<RemoteHostSummary[]>([])
  useEffect(() => subscribeRemoteHosts(setHosts), [])
  const [browseHost, setBrowseHost] = useState('')
  useEffect(() => subscribeFilesTabOpen(() => {
    setTab('files')
    setBrowseHost((current) => current || hostsRef.current[0]?.id || '')
  }), [])
  const hostsRef = useRef(hosts)
  hostsRef.current = hosts
  useEffect(() => {
    // Si el equipo que estábamos mirando se desconectó, volvemos al PC.
    if (browseHost && !hosts.some((host) => host.id === browseHost)) setBrowseHost('')
  }, [hosts, browseHost])
  useEffect(() => {
    // El taller remoto manda sobre el modo «solo mirar».
    if (remote) setBrowseHost('')
  }, [remote])
  const startX = useRef(0)
  const startW = useRef(width)
  const widthRef = useRef(width)

  useEffect(() => {
    widthRef.current = width
  }, [width])

  useEffect(() => {
    localStorage.setItem(TAB_KEY, tab)
  }, [tab])

  useEffect(() => {
    if (!resizing) return
    const onMove = (event: PointerEvent) => {
      const next = Math.min(MAX_WIDTH, Math.max(MIN_WIDTH, startW.current + (event.clientX - startX.current)))
      onWidthChange(next)
    }
    const onUp = () => {
      setResizing(false)
      localStorage.setItem('estarus_chats_width', String(widthRef.current))
    }
    window.addEventListener('pointermove', onMove)
    window.addEventListener('pointerup', onUp)
    window.addEventListener('pointercancel', onUp)
    return () => {
      window.removeEventListener('pointermove', onMove)
      window.removeEventListener('pointerup', onUp)
      window.removeEventListener('pointercancel', onUp)
    }
  }, [resizing, onWidthChange])

  if (!open) return null

  const activeMeta = tabs.find((item) => item.id === tab) ?? tabs[0]

  return (
    <aside className={`chats-side-panel ${resizing ? 'resizing' : ''}`} aria-label={activeMeta.label}>
      <header className="chats-side-head">
        <div className="side-tabs" role="tablist" aria-label="Paneles laterales">
          {tabs.map((item) => {
            const Icon = item.icon
            return (
              <button
                key={item.id}
                type="button"
                role="tab"
                aria-selected={tab === item.id}
                className={`side-tab ${tab === item.id ? 'active' : ''}`}
                onClick={() => setTab(item.id)}
                data-label={item.short}
                aria-label={item.label}
                title={`${item.label} — ${item.short}`}
              >
                <Icon size={14} />
                <span className="btn-label">{item.label}</span>
              </button>
            )
          })}
        </div>
      </header>

      {hosts.length > 0 && !remote && (
        <button
          type="button"
          className="ws-remote-banner"
          onClick={() => {
            setBrowseHost(hosts[0]?.id || '')
            setTab('files')
          }}
          title="Ver la carpeta de la máquina conectada"
        >
          <Server size={13} />
          <span className="ws-remote-banner-text">
            {hosts.map((host) => host.name).join(' · ')}
            {hosts.length > 1 ? '' : ' conectada'}
          </span>
          <em>Ver archivos</em>
        </button>
      )}

      {tab === 'chats' && (
        <button
          type="button"
          className="chats-side-new"
          onClick={() => {
            onNewChat()
            invalidateChatSessionCache()
          }}
        >
          <Plus size={15} /> <span className="btn-label">Nueva conversación</span>
        </button>
      )}

      <div
        className={`chats-side-body ${tab !== 'chats' ? 'is-panel' : ''}`}
        role="tabpanel"
        aria-label={activeMeta.label}
      >
        {tab === 'chats' && (
          <ChatSessionsList
            activeSessionId={activeSessionId}
            busyIds={busyIds}
            onOpenSession={(id) => {
              onOpenSession(id)
            }}
            onDeleted={(id) => {
              forgetChatViewState(id)
              if (id === activeSessionId) onNewChat()
            }}
            onRenamed={() => {
              /* list refresh via events; active title updated in NewWorkspace */
            }}
          />
        )}
        {tab === 'files' && remote && (
          <RemoteFilesPanel
            active
            hosts={hosts}
            hostID={remote.hostID}
            hostName={remote.hostName}
            workshopDir={remote.dir}
            onUseHere={(hostID, dir) => requestRemoteWorkshopHere(hostID, dir)}
          />
        )}
        {tab === 'files' && !remote && browseHost && (
          <RemoteFilesPanel
            active
            hosts={hosts}
            hostID={browseHost}
            workshopDir=""
            onUseHere={(hostID, dir) => requestRemoteWorkshopHere(hostID, dir)}
          />
        )}
        {tab === 'files' && !remote && !browseHost && <WorkspaceFilesPanel active sessionKey={activeSessionId || '__nuevo__'} />}
        {tab === 'changes' && remote && (
          <RemoteChangesPanel active hostID={remote.hostID} hostName={remote.hostName} dir={remote.dir} />
        )}
        {tab === 'changes' && !remote && <WorkspaceChangesPanel active />}
      </div>
      <div
        className="chats-resize-handle"
        role="separator"
        aria-orientation="vertical"
        aria-label="Redimensionar panel lateral"
        title="Arrastra para ajustar"
        onPointerDown={(event) => {
          event.preventDefault()
          startX.current = event.clientX
          startW.current = width
          setResizing(true)
        }}
      />
    </aside>
  )
}
