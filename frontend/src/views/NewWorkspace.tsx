import { useEffect, useMemo, useRef, useState, type DragEvent } from 'react'
import { appBridge } from '../core/bridge'
import { wailsRuntime } from '../core/wails-runtime'
import { readAdminPrefs } from '../core/adminPrefs'
import {
  ArrowDown,
  ArrowUp,
  Brain,
  Globe,
  ChevronDown,
  FolderOpen,
  Hand,
  ListChecks,
  Mic,
  MicOff,
  MousePointer2,
  Paperclip,
  Pencil,
  PencilOff,
  Plus,
  RotateCcw,
  Server,
  Shield,
  ShieldAlert,
  Square,
  Upload,
  Users,
  X,
} from 'lucide-react'
import { MessageBody, ThinkingDisclosure } from '../components/MessageBody'
import { ToolActivityList, groupThreadMessages, type ActivityMessage } from '../components/ToolActivity'
import { HOLD_THREAD_EVENT } from '../core/threadAnchor'
import { attachLiveFileDetails, freezeLiveThought, isCancelRecapMessage, isMidTurnSpokenAside, leftoverLiveTimeline, mergeBufferedDelta, startsLikeFormingAside, stopRunningRows } from '../core/agentLive'
import { ModelHubPanel, type HubAIState } from './ModelHubPanel'
import { ModelQuickPicker } from '../components/ModelQuickPicker'
import { ContextPopover } from '../components/ContextPopover'
import { DitheredMark } from '../components/DitheredMark'
import { SelectionContextHost, ComposerContextHost } from '../components/SelectionContextMenu'
import { ConnectionRail } from '../components/ConnectionRail'
import { useConnectionStatus } from '../components/ConnectionButtons'
import { parseRemoteTarget } from '../core/connections'
import {
  lastRemoteDir,
  rememberRemoteDir,
  requestFilesTabOpen,
  setRemoteWorkshopContext,
  setRemoteWorkshopPickHandler,
  updateRemoteHosts,
} from '../core/remote-workshop'
import { ToolApprovalModal, type ToolApprovalRequest } from '../components/ToolApprovalModal'
import { PlanApprovalCard, type PlanProposal } from '../components/PlanApprovalModal'
import { acceptsTurnEvent } from '../core/turnEvents'

// Interaccion clicable (interfaz, no sólo comandos): pregunta structurada del
// agente (ask_user), todos del plan (todo_write) y tareas en background.
export type TodoItem = {
  content: string
  status?: string
  priority?: string
}

export type AskUserQuestion = {
  session_id: string
  question: string
  options: Array<{ label: string; description?: string }>
  multiSelect: boolean
}
import {
  ALWAYS_ON_TOOLS,
  baseName,
  clearComposerDraft,
  estimateThreadTokens,
  estimateTokens,
  normalizePermission,
  formatUserError,
  permissionLabels,
  stripThinkMarkup,
  readComposerDraft,
  readStoredPermission,
  readThreadScroll,
  rememberActiveSession,
  readActiveSession,
  resolveChatProvider,
  shouldPreferCentralita,
  tempId,
  writeComposerDraft,
  writeThreadScroll,
  type PermissionMode,
  type WorkspaceAttachment as Attachment,
} from '../core/workspaceShared'
import { normalizeLegacyPage } from '../core/legacyPages'
import { AgentLiveView, pushLiveCapture, type LiveCapture } from '../components/AgentLiveView'
import { ActivationGate } from '../components/ActivationGate'
import { GetCentralitaState } from '../../bindings/estarus.local/core/internal/estarus/app'
import '../styles/new-workspace.css'

// Herramientas web del modo «Chat» cuando «Buscar en internet» está activado:
// solo búsqueda y lectura de páginas — ni shell ni archivos.
const WEB_CHAT_TOOLS = ['web_search', 'web_fetch']

type Message = {
  id: string
  role: 'user' | 'assistant' | 'tool'
  content: string
  reasoning?: string
  details?: string
  preview?: string
  created_at: string
  tool_name?: string
  tool_title?: string
  running?: boolean
  draft?: boolean
  images?: string[]
}

function insertToolsBeforeLastAssistant(messages: Message[], extra: Message[]): Message[] {
  if (!extra.length) return messages
  const msgs = [...messages]
  let index = msgs.length - 1
  while (index >= 0 && msgs[index].role === 'assistant') index -= 1
  msgs.splice(index + 1, 0, ...extra)
  return msgs
}

function mergeLiveAssistantIntoSession(loaded: Session, liveContent: string, extras: Message[] = []): Session {
  const messages = [...(loaded.messages || [])]
  const has = (text: string) => messages.some((item) => (
    item.role === 'assistant' && String(item.content || '').trim() === text
  ))
  const take = (body: string, seed?: Message) => {
    const text = stripThinkMarkup(body).trim()
    if (text.length < 4 || isCancelRecapMessage(text) || isMidTurnSpokenAside(text)) return
    if (has(text)) return
    messages.push({
      id: seed?.id || tempId('message'),
      role: 'assistant',
      content: text,
      created_at: seed?.created_at || new Date().toISOString(),
    })
  }
  for (const item of extras) {
    if (item.role === 'assistant') take(item.content, item)
  }
  take(liveContent)
  return { ...loaded, messages }
}

function isHiddenContinuePrompt(content: string) {
  return /^continúa?\.\s*el turno anterior se canceló/i.test(String(content || '').trim())
}

type Session = { id: string; title: string; permission: string; mode?: 'chat' | 'agent'; goal_mode?: boolean; goal_text?: string; plan_mode?: boolean; needs_resume?: boolean; active_turn_id?: string; tools?: string[]; shared?: boolean; group_id?: string; ssh_target?: string; workspace_root?: string; messages: Message[] }
type LocalAIState = HubAIState

type SlashResult = {
  kind: 'builtin' | 'prompt' | 'unknown' | 'new'
  text?: string
  prompt?: string
  new_chat?: boolean
  session?: Session
}

type CommandInfo = {
  name: string
  builtin: boolean
  usage: string
  description: string
  source?: string
}

type Bridge = {
  GetCoworkState: () => Promise<{ sessions: Session[] }>
  GetCoworkSession?: (sessionID: string) => Promise<Session>
  CreateCoworkSession: (title: string, permission: string) => Promise<Session>
  CreateNuevoSession?: (title: string) => Promise<Session>
  SendCoworkMessage: (sessionID: string, prompt: string, permission: string) => Promise<Session>
  ResumeCanceledCoworkTurn?: (sessionID: string) => Promise<Session>
  CancelCoworkGeneration?: () => Promise<void>
  /** R52: con dos ventanas generando a la vez, el Stop conoce su sesión y tiene que cancelar ESA, no la del espejo global. */
  CancelCoworkGenerationFor?: (sessionID: string) => Promise<void>
  IsCoworkGenerating?: () => Promise<boolean>
  PendingAgentToolApproval?: (sessionID: string) => Promise<{ id: string; name: string; title: string; paths?: string[]; summary?: string } | null>
  /** Editar un mensaje propio y reejecutar desde ahí (rebobina el transcript). */
  EditCoworkMessageAndRerun?: (sessionID: string, messageID: string, newPrompt: string) => Promise<Session>
  /** Reejecutar el último mensaje propio y sustituir su respuesta. */
  RegenerateCoworkTurn?: (sessionID: string) => Promise<Session>
  GetChatReasoningEnabled?: () => Promise<{ enabled?: boolean }>
  GetWebSearchEnabled?: () => Promise<{ enabled?: boolean }>
  SetWebSearchEnabled?: (enabled: boolean) => Promise<{ enabled?: boolean }>
  GetEditsEnabled?: () => Promise<{ enabled?: boolean }>
  SetEditsEnabled?: (enabled: boolean) => Promise<{ enabled?: boolean }>
  SetChatReasoningEnabled?: (enabled: boolean) => Promise<{ enabled?: boolean }>
  SetCoworkSessionTools?: (sessionID: string, tools: string[]) => Promise<Session>
  SetCoworkSessionMode?: (sessionID: string, mode: string) => Promise<Session>
  SetCoworkSessionGoalMode?: (sessionID: string, enabled: boolean) => Promise<Session>
  SetCoworkSessionPlanMode?: (sessionID: string, enabled: boolean) => Promise<Session>
  GetComputerUseEnabled?: () => Promise<boolean>
  SetComputerUseEnabled?: (on: boolean) => Promise<void>
  SetCoworkSessionPermission?: (sessionID: string, permission: string) => Promise<Session>
  RunSlashCommand?: (sessionID: string, text: string) => Promise<SlashResult>
  ListCommands?: () => Promise<CommandInfo[]>
  ShareCoworkSessionToGroup?: (sessionID: string, shared: boolean) => Promise<Session>
  GetInterruptedTurn?: () => Promise<{
    present?: boolean
    reason?: string
    session_id?: string
    prompt?: string
    workspace?: string
    target_file?: string
    continue_marker?: boolean
  }>
  DismissInterruptedTurn?: () => Promise<{ present?: boolean }>
  DismissIncompleteCoworkTurn?: (sessionID: string) => Promise<{ present?: boolean }>
  GetAgentWorkspaceRoot?: () => Promise<string>
  SetAgentWorkspaceRoot?: (path: string) => Promise<string>
  SetSessionWorkspaceRoot?: (sessionID: string, path: string) => Promise<Session>
  PickAndSetAgentWorkspaceRoot?: () => Promise<string>
  SetSessionRemoteTarget?: (sessionID: string, hostID: string, remotePath: string) => Promise<Session>
  ClearSessionRemoteTarget?: (sessionID: string) => Promise<Session>
  ResolveAgentToolApproval?: (id: string, allow: boolean) => Promise<void>
  AlwaysAllowAgentTool?: (id: string) => Promise<void>
  ResolveAgentPlanApproval?: (sessionID: string, turnID: string, approve: boolean) => Promise<void>
  AllowAgentToolsForTurn?: () => Promise<void>
  AllowAgentToolsForTurnFor?: (sessionID: string) => Promise<void>
  // R62: variante con informe (devuelve error si no hay pregunta en espera,
  // en vez de tragar en silencio); el antiguo SendUserAnswer sigue vivo en Go
  // por compatibilidad, pero la UI ya no lo usa.
  SendUserAnswerChecked?: (sessionID: string, answer: string) => Promise<void>
  ListTodos?: () => Promise<TodoItem[]>
  UndoAgentFile?: (path: string) => Promise<unknown>
  OpenAgentPath?: (path: string) => Promise<void>
  PatchCoworkLastAssistant?: (sessionID: string, content: string, reasoning: string) => Promise<Session>
  AppendCoworkAssistant?: (sessionID: string, content: string) => Promise<Session>
  GetLocalAIState: () => Promise<LocalAIState>
  SyncSparkAccount?: () => Promise<{ model?: string; message?: string }>
  LoadLMStudioModel: (modelKey: string, contextLength: number) => Promise<LocalAIState>
  UseLMStudioModel: (modelKey: string) => Promise<LocalAIState>
  StartLMStudioServer: () => Promise<LocalAIState>
  SetAIProvider?: (provider: string) => Promise<LocalAIState>
  EnsureEstarusAIRuntime?: () => Promise<LocalAIState>
  ImportEstarusModel?: () => Promise<LocalAIState>
  StartEstarusAIServer?: (modelKey: string, contextLength: number, gpuLayers: number) => Promise<LocalAIState>
  StopEstarusAIServer?: () => Promise<LocalAIState>
  SetEstarusHubSettings?: (contextLength: number, gpuLayers: number) => Promise<LocalAIState>
  GetSystemResources?: () => Promise<unknown>
  OpenEstarusModelsFolder?: () => Promise<void>
  GetEstarusModelsDir?: () => Promise<string>
  PickWorkingFolder?: () => Promise<string>
  PickWorkspaceFiles?: () => Promise<string[]>
  SavePastedImage?: (dataURL: string) => Promise<string>
  ClassifyFiles?: (paths: string[]) => Promise<Array<{
    path: string
    label: string
    description: string
    mime: string
    group: string
    is_text: boolean
    score: number
    source: string
  }>>
  ReadMediaDataURL?: (path: string) => Promise<string>
  OpenExternalURL?: (url: string) => Promise<void>
  ResolveOrchestratorIntent?: (prompt: string) => Promise<{
    action: string
    page: string
    reply: string
    prompt: string
    leads?: { terms: string; location: string; radius_km: number; auto_start: boolean }
    project?: { name: string; description: string }
  }>
  CreateProject?: (request: {
    name: string
    description: string
    accent: string
    modules: string[]
    notes: string
    session_id?: string
    working_dir?: string
  }) => Promise<{ id: string }>
  DeleteCoworkSession?: (sessionID: string) => Promise<void>
  ListCoworkSessions?: () => Promise<Array<{ id: string; title?: string }>>
  PruneEmptyCoworkSessions?: () => Promise<void>
  EnsureProjectForSession?: (sessionID: string, title: string, workingDir: string) => Promise<{ id: string }>
  /** Dictado del chat: motor Whisper local compartido con el Estudio de vídeo. */
  GetTranscriptionStatus?: () => Promise<{ ready?: boolean; engine_installed?: boolean; model_installed?: boolean }>
  InstallTranscriptionModel?: () => Promise<unknown>
  TranscribeAudio?: (request: { audio_base64: string; file_name: string; language: string }) => Promise<{ text?: string; language?: string }>
}

const bridge = () => appBridge<Bridge>()

const quotes = [
  { title: 'Un sueño es algo que te construyes tú.', sub: 'Solo háblale.' },
  { title: '¿Qué vamos a hacer ahora?', sub: 'Pide, adjunta o arrastra.' },
  { title: 'Estarus trabaja en local.', sub: 'Tú decides el siguiente paso.' },
]

const permissionIcons: Record<PermissionMode, typeof Hand> = {
  ask: Hand,
  project: Shield,
  autonomous: ShieldAlert,
}

type SessionMode = 'chat' | 'agent'

function ContextInfinity({ pct }: { pct: number }) {
  const fill = Math.max(0, Math.min(1, pct / 100))
  const infinity = 'M12 12c-2-2.67-4-4-6-4a4 4 0 1 0 0 8c2 0 4-1.33 6-4Zm0 0c2 2.67 4 4 6 4a4 4 0 0 0 0-8c-2 0-4 1.33-6 4Z'
  return (
    <svg className="context-infinity" viewBox="0 0 24 24" aria-hidden>
      <path className="context-infinity-track" d={infinity} fill="none" pathLength={1} />
      <path
        className="context-infinity-fill"
        d={infinity}
        fill="none"
        pathLength={1}
        style={{ ['--context-fill' as string]: String(fill) }}
      />
    </svg>
  )
}

// Dictado del chat con Whisper llocal: el webview graba con MediaRecorder,
// el puente Go pasa el clip por ffmpeg + whisper-cli y devuelve el texto.
// (Antes se fiaba de la Web Speech API, que nun esiste en WebView2: el botón
// nunca faía nada.)
type VoiceStage = 'off' | 'preparing' | 'recording' | 'transcribing'

function isImageAttachment(item: Attachment) {
  if (item.kind !== 'file') return false
  if (item.previewUrl?.startsWith('data:image/')) return true
  const hint = `${item.label || ''} ${item.description || ''} ${item.name}`.toLowerCase()
  if (hint.includes('image') || hint.includes('imagen') || hint.includes('foto')) return true
  return /\.(png|jpe?g|gif|webp|bmp|svg)$/i.test(item.name || item.path)
}

function AttachmentChip({
  item,
  onRemove,
}: {
  item: Attachment
  onRemove: () => void
}) {
  const image = isImageAttachment(item)
  return (
    <span className={`attach-chip ${image ? 'has-preview' : ''}`}>
      {image && item.previewUrl && (
        <span className="attach-chip-preview" aria-hidden>
          <img src={item.previewUrl} alt="" />
        </span>
      )}
      <button type="button" className="attach-chip-main" onClick={onRemove} data-tip={item.path}>
        {image && item.previewUrl ? (
          <img className="attach-chip-thumb" src={item.previewUrl} alt="" />
        ) : item.kind === 'folder' ? (
          <FolderOpen size={13} />
        ) : (
          <Paperclip size={13} />
        )}
        <span>{item.name}{item.label ? ` · ${item.label}` : ''}</span>
        <X size={12} />
      </button>
    </span>
  )
}

export default function NewWorkspace({
  visible = true,
  initialLocalAI = null,
  isAdmin = false,
  canSpark = true,
  resetToken = 0,
  onNavigate,
  onFocusProject,
  onNewChat,
  resumeSessionId,
  resumeWorkingDir,
  resumeNonce = 0,
  onActiveSessionChange,
  onResumeConsumed,
  pendingPlan = null,
  onPlanApprove,
  onPlanReject,
}: {
  visible?: boolean
  initialLocalAI?: LocalAIState | null
  isAdmin?: boolean
  /** P2.4: sin el feature `spark` del asiento el riel de conexiones no se muestra. */
  canSpark?: boolean
  resetToken?: number
  onNavigate: (page: string) => void
  onFocusProject: (id: string) => void
  onNewChat?: () => void
  resumeSessionId?: string
  resumeWorkingDir?: string
  resumeNonce?: number
  onActiveSessionChange?: (sessionId: string) => void
  onResumeConsumed?: () => void
  chatsPanelOpen?: boolean
  onToggleChatsPanel?: () => void
  pendingPlan?: { session_id: string; turn_id: string; plan: PlanProposal } | null
  onPlanApprove?: () => void
  onPlanReject?: () => void
}) {
  const [quote] = useState(() => quotes[Math.floor(Math.random() * quotes.length)])
  // El primer render pilla el borrador de la sesión activa: así lo escrito
  // sobrevive a cerrar Estarus. El cajón «chat nuevo» NO se reutiliza nunca —
  // si no, un resto suelto (un «?» de prueba) saldría en cada chat nuevo.
  const [prompt, setPrompt] = useState(() => {
    const active = readActiveSession()
    if (!active) {
      clearComposerDraft(null)
      return ''
    }
    return readComposerDraft(active)
  })
  const [sending, setSending] = useState(false)
  const sendingRef = useRef(false)
  // Espejo de la prop `visible` para leerla desde listeners sin re-suscribir.
  const visibleRef = useRef(visible)
  visibleRef.current = visible
  sendingRef.current = sending
  const [turnClock, setTurnClock] = useState({ start: 0, end: 0 })
  const [error, setError] = useState('')
  const [status, setStatus] = useState('')
  const [session, setSession] = useState<Session | null>(null)
  // ── Taller remoto (SSH) ───────────────────────────────────────────────────
  // El chip del composer cambia entre trabajar dentro de un equipo conectado
  // y trabajar en este PC. El destino vive en la sesión (ssh_target), así que
  // cada chat recuerda el suyo; el lateral (Archivos/Cambios) lo lee del store.
  const connectionStatus = useConnectionStatus()
  const pendingRemoteRef = useRef<{ hostID: string; dir: string } | null>(null)
  const remoteHosts = connectionStatus.remote?.hosts ?? []
  const sessionRemote = parseRemoteTarget(session?.ssh_target)
  const workshopHost = sessionRemote
    ? remoteHosts.find((host) => host.id === sessionRemote.hostID) ?? null
    : remoteHosts.find((host) => host.connected && host.ai_access) ?? remoteHosts.find((host) => host.connected) ?? null
  useEffect(() => {
    const target = parseRemoteTarget(session?.ssh_target)
    if (!target || !session?.id) {
      setRemoteWorkshopContext(null)
      return
    }
    const host = (connectionStatus.remote?.hosts ?? []).find((item) => item.id === target.hostID)
    setRemoteWorkshopContext({
      sessionID: session.id,
      hostID: target.hostID,
      hostName: host?.name || target.hostID,
      dir: target.dir,
    })
  }, [session?.id, session?.ssh_target, connectionStatus.remote])
  // El chip enseña SIEMPRE qué ha pasado: encendido, espera (chat sin crear)
  // o el motivo concreto en la línea de estado. Nada de clics mudos.
  const [remotePending, setRemotePending] = useState(false)
  // Publica las máquinas conectadas para el banner del lateral.
  useEffect(() => {
    const connected = (connectionStatus.remote?.hosts ?? [])
      .filter((host) => host.connected)
      .map((host) => ({ id: host.id, name: host.name, connected: true, aiAccess: Boolean(host.ai_access) }))
    updateRemoteHosts(connected)
    return () => updateRemoteHosts(null)
  }, [connectionStatus.remote])
  const applyRemoteDir = (sid: string, hostID: string, dir: string) => {
    const fn = bridge()?.SetSessionRemoteTarget
    if (!fn) {
      setError('Falta el puente del taller remoto: cierra y vuelve a abrir Estarus.')
      setRemotePending(false)
      return
    }
    void fn(sid, hostID, dir)
      .then((updated) => {
        // R47: el bridge puede aterrizar tras un cambio de chat; la cabecera
        // (tools/ssh_target) de la sesión de la que venimos no puede pisar la
        // del destino. La ruta de turno ya usa esta guarda (R19-style).
        if (updated && sessionIdRef.current === sid) setSession(updated)
        const landed = parseRemoteTarget(updated?.ssh_target)
        if (landed?.dir) rememberRemoteDir(landed.hostID, landed.dir)
      })
      .catch((reason) => setError(formatUserError(reason)))
      .finally(() => setRemotePending(false))
  }
  const startRemoteWorkshop = (hostID: string, dir: string) => {
    const sid = session?.id || sessionIdRef.current || ''
    if (!sid) {
      // Chat aún sin crear: el destino se aplica justo después de crearlo,
      // pero el chip ya se enciende en espera para que el clic se note.
      pendingRemoteRef.current = { hostID, dir }
      setRemotePending(true)
      setStatus('Taller remoto en espera: se activa al enviar el primer mensaje.')
      requestFilesTabOpen()
      return
    }
    setStatus('')
    applyRemoteDir(sid, hostID, dir)
    requestFilesTabOpen()
  }
  const startRemoteRef = useRef(startRemoteWorkshop)
  startRemoteRef.current = startRemoteWorkshop
  useEffect(() => {
    setRemoteWorkshopPickHandler((hostID, dir) => startRemoteRef.current(hostID, dir))
    return () => {
      setRemoteWorkshopPickHandler(null)
    }
  }, [])
  const toggleRemoteWorkshop = () => {
    if (sessionRemote) {
      const fnClear = bridge()?.ClearSessionRemoteTarget
      if (!fnClear) {
        setError('Falta el puente del taller remoto: cierra y vuelve a abrir Estarus.')
        return
      }
      if (!session?.id) return
      const clearSid = session.id
      void fnClear(clearSid)
        .then((updated) => { if (updated && sessionIdRef.current === clearSid) setSession(updated) }) // R47
        .catch((reason) => setError(formatUserError(reason)))
      pendingRemoteRef.current = null
      setRemotePending(false)
      setStatus('')
      return
    }
    if (remotePending) {
      pendingRemoteRef.current = null
      setRemotePending(false)
      setStatus('')
      return
    }
    const host = workshopHost
    if (!host) {
      setError('Conecta primero una máquina en Conexiones (riel de la izquierda del chat).')
      return
    }
    if (!host.connected) {
      setError(`${host.name} está desconectada: reconéctala en Conexiones.`)
      return
    }
    if (!host.ai_access) {
      setError(`Activa antes el interruptor «IA» de ${host.name} en Conexiones para poder trabajar allí.`)
      return
    }
    startRemoteWorkshop(host.id, lastRemoteDir(host.id))
  }
  const [slashCommands, setSlashCommands] = useState<CommandInfo[]>([])
  const slashQuery = (() => {
    const t = prompt.trim()
    return t.startsWith('/') ? t.replace(/^\//, '').trim().toLowerCase() : ''
  })()
  const slashMatches = slashQuery
    ? slashCommands.filter((cmd) => cmd.name.toLowerCase().startsWith(slashQuery))
    : []
  useEffect(() => {
    void bridge()?.ListCommands?.()
      .then((items) => setSlashCommands(items || []))
      .catch(() => setSlashCommands([]))
  }, [])
  const [pendingUser, setPendingUser] = useState<Message | null>(null)
  const [streamAssistant, setStreamAssistant] = useState<Message | null>(null)
  const [streamTools, setStreamTools] = useState<Message[]>([])
  const streamToolsRef = useRef<Message[]>([])
  streamToolsRef.current = streamTools
  const [turnAsides, setTurnAsides] = useState<Message[]>([])
  const turnAsidesRef = useRef<Message[]>([])
  turnAsidesRef.current = turnAsides
  // «Lo que ve Estarus»: capturas en vivo del agente para el panel derecho.
  const [liveCaptures, setLiveCaptures] = useState<LiveCapture[]>([])
  const [liveViewOpen, setLiveViewOpen] = useState(false)
  // R33: «Lo que ve Estarus» no puede abrirse en cada captura — en browsing de
  // 20 pantallas sería un secuestro de vista. El panel se auto-trajo UNA vez
  // por turno; el resto de capturas alimentan el panel ya abierto (o el rincón
  // que el usuario ya eligió cerrar).
  const liveViewAutoOpenedRef = useRef(false)
  // Puerta de activación: si nunca se configuró Control y el usuario no
  // pidió saltarla, la app arranca pidiendo la clave de acceso.
  const [controlConfigured, setControlConfigured] = useState<boolean | null>(null)
  const [gateSkipped, setGateSkipped] = useState(() => localStorage.getItem('estarus.gate.skip') === '1')

  useEffect(() => {
    let alive = true
    GetCentralitaState()
      .then((state) => {
        if (alive) setControlConfigured(Boolean(state?.configured))
      })
      .catch(() => {
        if (alive) setControlConfigured(false)
      })
    return () => {
      alive = false
    }
  }, [])
  const [localAI, setLocalAI] = useState<LocalAIState | null>(initialLocalAI)
  const [adminPrefs, setAdminPrefs] = useState(readAdminPrefs)
  const [liveTokS, setLiveTokS] = useState(0)
  const [liveTokEstimated, setLiveTokEstimated] = useState(true)
  const [modelsOpen, setModelsOpen] = useState(false)
  const [hubSettings, setHubSettings] = useState(false)
  // Popover del chip de contexto (desglose de memoria) — independiente del hub.
  const [contextOpen, setContextOpen] = useState(false)
  const [attachOpen, setAttachOpen] = useState(false)
  const [permissionOpen, setPermissionOpen] = useState(false)
  const [permission, setPermission] = useState<PermissionMode>(() => readStoredPermission())
  const [reasoningEnabled, setReasoningEnabled] = useState(true)
  // «Buscar en internet»: con ON, también los chats del modo «Chat» pueden
  // consultar la web (web_search/web_fetch) para responder preguntas frescas.
  // Default ON de serie; si el usuario lo apaga, el backend persiste el valor.
  const [webEnabled, setWebEnabled] = useState(true)
  // «Modificación»: con OFF el agente queda de solo lectura (nada de editar,
  // borrar, mover, shell ni git que escribe). Default ON (comportamiento de
  // siempre); el estado vive en el backend (chat_edits.txt).
  const [editsEnabled, setEditsEnabled] = useState(true)
  const [sessionMode, setSessionMode] = useState<SessionMode>('chat')
  const [planMode, setPlanMode] = useState(false)
  const [computerOn, setComputerOn] = useState(false)
  const [pendingAsk, setPendingAsk] = useState<AskUserQuestion | null>(null)
  // Respuesta libre escrita por el usuario en la tarjeta de ask_user.
  const [askFreeText, setAskFreeText] = useState('')
  // Modo edición de un mensaje anterior (paridad ZCode): al enviar, el
  // transcript rebobina hasta ese mensaje y el turno se reejecuta.
  const [editingMessage, setEditingMessage] = useState<{ id: string; text: string } | null>(null)
  const [workspaceRoot, setWorkspaceRoot] = useState('')
  const [pendingTool, setPendingTool] = useState<ToolApprovalRequest | null>(null)
  const [attachments, setAttachments] = useState<Attachment[]>([])
  const [voiceStage, setVoiceStage] = useState<VoiceStage>('off')
  const [voiceProgress, setVoiceProgress] = useState(-1)
  const listening = voiceStage !== 'off'
  const [dragOver, setDragOver] = useState(false)
  const [hubBusy, setHubBusy] = useState(false)
  const [loadProgress, setLoadProgress] = useState<{ percent: number; message: string } | null>(null)
  const [modelsDir, setModelsDir] = useState('')
  const [showJumpDown, setShowJumpDown] = useState(false)
  const showJumpDownRef = useRef(false)
  showJumpDownRef.current = showJumpDown
  const [freshChatConfirm, setFreshChatConfirm] = useState(false)
  const [canceledTurn, setCanceledTurn] = useState<{ session_id?: string; workspace?: string } | null>(null)
  const [interruptedTurn, setInterruptedTurn] = useState<{
    session_id?: string
    prompt?: string
    workspace?: string
    target_file?: string
    continue_marker?: boolean
  } | null>(null)
  const recorderRef = useRef<MediaRecorder | null>(null)
  const micStreamRef = useRef<MediaStream | null>(null)
  const micChunksRef = useRef<Blob[]>([])
  const micCancelRef = useRef(false)
  // El chip «Enviar dictado» para la grabación y manda el texto al terminar
  // la transcripción (sin esperar al usuario).
  const micSendRef = useRef(false)
  // Cancelar mientras aún se prepara el modelo / se abre el micro: el token
  // cambia y el intento en vuelo se tira a la basura al resolverse.
  const micTokenRef = useRef(0)
  const fileInputRef = useRef<HTMLInputElement>(null)
  const workspaceRef = useRef<HTMLDivElement>(null)
  const threadRef = useRef<HTMLDivElement>(null)
  const attachWrapRef = useRef<HTMLDivElement>(null)
  const attachMenuRef = useRef<HTMLDivElement>(null)
  const permissionWrapRef = useRef<HTMLDivElement>(null)
  const modelWrapRef = useRef<HTMLDivElement>(null)
  const resumeCbRef = useRef(onResumeConsumed)
  const activeSessionCbRef = useRef(onActiveSessionChange)
  const bootedResumeRef = useRef('')
  const resetSeenRef = useRef(resetToken)
  const stickToBottomRef = useRef(true)
  const userScrollLockUntilRef = useRef(0)
  const restoringScrollRef = useRef(false)
  const threadScrollTimerRef = useRef(0)
  const promptRef = useRef(prompt)
  const textareaRef = useRef<HTMLTextAreaElement>(null)
  const sessionIdRef = useRef<string | null>(null)
  const persistLiveTranscriptRef = useRef<() => Promise<void>>(async () => undefined)
  const turnWaitRef = useRef<{ sessionId: string; turnId: string; resolve: (error: string) => void } | null>(null)
  const lastTurnRef = useRef<{ sessionId: string; turnId: string; error: string } | null>(null)
  const expectedTurnRef = useRef('')
  // Tras Detener, la cancelación del backend es asíncrona: los deltas y el
  // ai:chat-done que lleguen tarde NO deben repintar la burbuja (paridad
  // ZCode: retract al detener). Se reactiva al empezar un turno nuevo.
  const cancelPaintRef = useRef(false)

  // Escape clears a stuck "Cargando modelo" if hubBusy got stuck (e.g. settings ops).
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || !hubBusy) return
      setHubBusy(false)
      setLoadProgress(null)
      setStatus('')
    }
    document.addEventListener('keydown', onKey)
    return () => document.removeEventListener('keydown', onKey)
  }, [hubBusy])

  useEffect(() => {
    resumeCbRef.current = onResumeConsumed
  }, [onResumeConsumed])

  useEffect(() => {
    activeSessionCbRef.current = onActiveSessionChange
  }, [onActiveSessionChange])

  useEffect(() => {
    promptRef.current = prompt
  }, [prompt])

  // Composer estilo ZCode: crece con lo que escribes (hasta ~un tercio del
  // alto de la ventana; de ahí en adelante scrollea dentro). Al vaciarse al
  // enviar, vuelve a su tamaño natural.
  useEffect(() => {
    const el = textareaRef.current
    if (!el) return
    el.style.height = 'auto'
    const max = Math.max(170, Math.floor(window.innerHeight * 0.32))
    const height = Math.min(el.scrollHeight, max)
    el.style.height = `${height}px`
    el.style.overflowY = el.scrollHeight > max ? 'auto' : 'hidden'
  }, [prompt])

  useEffect(() => {
    sessionIdRef.current = session?.id || null
  }, [session?.id])

  useEffect(() => {
    writeComposerDraft(session?.id, prompt)
  }, [prompt, session?.id])

  useEffect(() => {
    const persist = () => {
      writeComposerDraft(sessionIdRef.current, promptRef.current)
      void persistLiveTranscriptRef.current()
    }
    const onVisibility = () => {
      if (document.visibilityState === 'hidden') persist()
    }
    window.addEventListener('pagehide', persist)
    window.addEventListener('beforeunload', persist)
    document.addEventListener('visibilitychange', onVisibility)
    return () => {
      persist()
      window.removeEventListener('pagehide', persist)
      window.removeEventListener('beforeunload', persist)
      document.removeEventListener('visibilitychange', onVisibility)
    }
  }, [])

  useEffect(() => {
    if (initialLocalAI) setLocalAI(initialLocalAI)
  }, [initialLocalAI])

  useEffect(() => {
    bridge()?.GetEstarusModelsDir?.().then(setModelsDir).catch(() => undefined)
    bridge()?.GetChatReasoningEnabled?.()
      .then((state) => {
        if (typeof state?.enabled === 'boolean') setReasoningEnabled(state.enabled)
      })
      .catch(() => undefined)
    bridge()?.GetWebSearchEnabled?.()
      .then((state) => {
        if (typeof state?.enabled === 'boolean') setWebEnabled(state.enabled)
      })
      .catch(() => undefined)
    bridge()?.GetEditsEnabled?.()
      .then((state) => {
        if (typeof state?.enabled === 'boolean') setEditsEnabled(state.enabled)
      })
      .catch(() => undefined)
    bridge()?.GetComputerUseEnabled?.()
      .then((on) => setComputerOn(Boolean(on)))
      .catch(() => undefined)
    // Sin carpeta heredada al arrancar: un chat nuevo empieza sin carpeta y
    // solo la usa si el usuario la elige para ESA conversación (0.1.30).
    bridge()?.GetInterruptedTurn?.()
      .then(async (got) => {
        const last = readActiveSession()
        const incompleteId = got?.present ? String(got.session_id || '').trim() : ''
        if (got?.present) {
          const resume = {
            session_id: got.session_id,
            prompt: got.prompt,
            workspace: got.workspace,
            target_file: got.target_file,
            continue_marker: !!got.continue_marker,
          }
          if (got.reason === 'canceled') {
            setCanceledTurn({ session_id: got.session_id, workspace: got.workspace })
          } else {
            setInterruptedTurn(resume)
          }
        }
        if (resumeSessionId) return
        const tryIds = [incompleteId, last].filter((id, index, all) => id && all.indexOf(id) === index)
        for (const id of tryIds) {
          const loaded = await bridge()?.GetCoworkSession?.(id)
          if (!loaded) continue
          const incomplete = Boolean(loaded.needs_resume || (got?.present && got.session_id === loaded.id))
          if (!incomplete) continue
          setSession(loaded)
          rememberActiveSession(loaded.id)
          if (loaded.needs_resume && got?.reason !== 'interrupted') {
            setCanceledTurn({
              session_id: loaded.id,
              workspace: got?.workspace || undefined,
            })
          }
          // El refeed del journal solo toca a SU sesión, y solo si la carpeta
          // sigue existiendo (el backend la valida).
          if (got?.workspace && got.session_id === loaded.id) {
            const ok = await bridge()?.SetSessionWorkspaceRoot?.(loaded.id, got.workspace)
              .then(() => true).catch(() => false)
            if (ok) setWorkspaceRoot(got.workspace)
          } else if (loaded.workspace_root) {
            const ok = await bridge()?.SetSessionWorkspaceRoot?.(loaded.id, loaded.workspace_root)
              .then(() => true).catch(() => false)
            if (ok) setWorkspaceRoot(loaded.workspace_root)
          }
          break
        }
      })
      .catch(() => undefined)
  }, [])

  useEffect(() => {
    if (!session?.id) return
    const mode = session.mode === 'agent' ? 'agent' : 'chat'
    setSessionMode(mode)
    setPlanMode(!!session.plan_mode)
  }, [session?.id, session?.mode, session?.plan_mode])

  useEffect(() => {
    bridge()?.GetLocalAIState().then(setLocalAI).catch(() => undefined)
  }, [])

  useEffect(() => {
    const refreshPrefs = () => setAdminPrefs(readAdminPrefs())
    const refreshEntitlements = () => {
      refreshPrefs()
      void bridge()?.GetLocalAIState?.().then(setLocalAI).catch(() => undefined)
    }
    window.addEventListener('estarus-admin-prefs', refreshPrefs)
    window.addEventListener('estarus-entitlements', refreshEntitlements)
    return () => {
      window.removeEventListener('estarus-admin-prefs', refreshPrefs)
      window.removeEventListener('estarus-entitlements', refreshEntitlements)
    }
  }, [])

  const streamBufRef = useRef({ content: '', reasoning: '', raf: 0 as number, timer: 0 as number, lastFlush: 0 })
  const thinkPaintRef = useRef({ raf: 0 as number, timer: 0 as number, last: 0 })
  // R68: temporizador dueña del apagado de la barra de carga del hub.
  const hubLoadTimerRef = useRef(0)
  const streamAssistantRef = useRef<Message | null>(null)
  const streamStartRef = useRef(0)

  persistLiveTranscriptRef.current = async () => {
    const id = sessionIdRef.current
    if (!id) return
    const texts: string[] = []
    const seen = new Set<string>()
    const push = (raw: string) => {
      const body = stripThinkMarkup(raw).trim()
      if (body.length < 4 || isCancelRecapMessage(body) || isMidTurnSpokenAside(body) || seen.has(body)) return
      seen.add(body)
      texts.push(body)
    }
    for (const item of turnAsidesRef.current) push(item.content)
    for (const item of streamToolsRef.current) {
      if (item.role === 'assistant') push(item.content)
    }
    push(streamBufRef.current.content || streamAssistantRef.current?.content || '')
    const api = bridge()
    for (const body of texts) {
      try {
        let next: Session | undefined
        next = await api?.AppendCoworkAssistant?.(id, body)
        if (!next) next = await api?.PatchCoworkLastAssistant?.(id, body, '')
        if (next && sessionIdRef.current === id && next.id === id && !streamToolsRef.current.length) {
          // Solo re-hidratamos el hilo desde el journal cuando no hay cola
          // rotatoria en vivo: con el turno activo, el journal ya trae las
          // herramientas del turno y sustituir aquí las duplicaría.
          const messages = next.messages
          setSession((prev) => (prev && prev.id === id ? { ...prev, messages } : prev))
        }
      } catch {
        /* keep going — the next text may still save */
      }
    }
  }

  const flushStreamBuf = () => {
    streamBufRef.current.raf = 0
    streamBufRef.current.timer = 0
    streamBufRef.current.lastFlush = performance.now()
    const { content, reasoning } = streamBufRef.current
    setStreamAssistant((prev) => {
      const base = prev || streamAssistantRef.current || {
        id: tempId('stream'),
        role: 'assistant' as const,
        content: '',
        reasoning: '',
        created_at: new Date().toISOString(),
      }
      const next = {
        ...base,
        content,
        reasoning: '',
      }
      streamAssistantRef.current = next
      return next
    })
    if (sending && streamStartRef.current > 0) {
      const elapsed = (performance.now() - streamStartRef.current) / 1000
      const runes = (content + reasoning).length
      if (elapsed > 0.05 && runes > 0) {
        setLiveTokS((runes / 4) / elapsed)
        setLiveTokEstimated(true)
      }
    }
  }

  // Long answers get re-parsed (markdown, code fences) on every flush, so the
  // cadence backs off as the message grows instead of running once per frame.
  const scheduleStreamFlush = () => {
    const buffer = streamBufRef.current
    if (buffer.raf || buffer.timer) return
    // Keep early reasoning snappy; only back off once the final answer is long.
    const minGap = buffer.content.length > 12000 ? 220 : buffer.content.length > 4000 ? 110 : 0
    const waited = performance.now() - buffer.lastFlush
    if (minGap > 0 && waited < minGap) {
      buffer.timer = window.setTimeout(flushStreamBuf, minGap - waited)
      return
    }
    buffer.raf = window.requestAnimationFrame(flushStreamBuf)
  }

  const cancelStreamFlush = () => {
    const buffer = streamBufRef.current
    if (buffer.raf) {
      cancelAnimationFrame(buffer.raf)
      buffer.raf = 0
    }
    if (buffer.timer) {
      window.clearTimeout(buffer.timer)
      buffer.timer = 0
    }
  }

  const paintLiveThought = () => {
    thinkPaintRef.current.raf = 0
    thinkPaintRef.current.timer = 0
    thinkPaintRef.current.last = performance.now()
    // Turno ya detenido/cancelado: ni una fila «Pensó» pidiendo más atrás.
    if (cancelPaintRef.current) return
    const text = stripThinkMarkup(streamBufRef.current.reasoning || '')
    if (!text.trim()) return
    setStreamTools((rows) => {
      const row = {
        id: 'tool-thinking',
        role: 'tool' as const,
        content: text,
        tool_name: 'thought',
        tool_title: 'Pensó',
        created_at: new Date().toISOString(),
        running: true,
      }
      const idx = rows.findIndex((item) => item.id === 'tool-thinking')
      if (idx >= 0) {
        const next = [...rows]
        next[idx] = row
        return next
      }
      return [...rows, row]
    })
    setStatus((status) => (/^reintentando/i.test(String(status).trim()) ? status : 'Pensando…'))
  }

  const scheduleThinkPaint = () => {
    const buffer = thinkPaintRef.current
    if (buffer.raf || buffer.timer) return
    const waited = performance.now() - buffer.last
    const minGap = buffer.last === 0 ? 0 : 90
    if (minGap > 0 && waited < minGap) {
      buffer.timer = window.setTimeout(() => {
        buffer.timer = 0
        paintLiveThought()
      }, minGap - waited)
      return
    }
    buffer.raf = window.requestAnimationFrame(paintLiveThought)
  }

  const cancelThinkPaint = () => {
    const buffer = thinkPaintRef.current
    if (buffer.raf) {
      cancelAnimationFrame(buffer.raf)
      buffer.raf = 0
    }
    if (buffer.timer) {
      window.clearTimeout(buffer.timer)
      buffer.timer = 0
    }
  }

  useEffect(() => {
    const runtime = wailsRuntime()
    if (!runtime?.EventsOn) return
    const acceptsPayload = (payload?: { session_id?: string; turn_id?: string }) => (
      acceptsTurnEvent(payload, sessionIdRef.current || '', expectedTurnRef.current)
    )
    const commitLiveSpoken = () => {
      const body = stripThinkMarkup(
        streamBufRef.current.content || streamAssistantRef.current?.content || '',
      ).trim()
      // La narración no es un paso de Acciones: al soltar el stream se apunta a
      // turnAsides (cola del turno, nunca al carril de herramientas) y se
      // vuelca al journal al instante, para que al volver de cualquier vista
      // el chat la re-hidrate sin duplicarla (el backend dedupe por texto).
      if (body.length < 4 || isCancelRecapMessage(body) || isMidTurnSpokenAside(body)) return
      const note = {
        id: tempId('aside'),
        role: 'assistant' as const,
        content: body,
        created_at: new Date().toISOString(),
      }
      // Cola rotatoria: la narración ya dicha entra al hilo en vivo en su punto
      // cronológico (justo antes del próximo paso) y se vuelca al journal al
      // instante, para que al volver de otra vista el chat la re-hidrate.
      const existing = turnAsidesRef.current
      if (!existing.some((item) => item.content === body)) {
        turnAsidesRef.current = [...existing, note]
        setTurnAsides(turnAsidesRef.current)
        setStreamTools((prev) => (prev.some((item) => item.role === 'assistant' && item.content === body) ? prev : [...prev, note]))
      }
      void persistLiveTranscriptRef.current()
    }
    const offLoad = runtime.EventsOn('ai:hub-load', (payload) => {
      const incoming = Math.max(0, Math.min(100, Number(payload?.percent ?? 0)))
      const message = String(payload?.message || 'Cargando modelo…')
      setLoadProgress((prev) => {
        const floor = prev?.percent ?? 0
        const percent = incoming < floor && incoming < 100 ? floor : Math.max(floor, incoming)
        return { percent, message }
      })
      setStatus(message)
      // R68: el temporizador de apagado lleva dueño: si llegan dos cargas
      // seguidas (una enmascara a la otra antes de los 900 ms), el timer viejo
      // no puede borrar el progreso de la nueva.
      if (hubLoadTimerRef.current) window.clearTimeout(hubLoadTimerRef.current)
      if (incoming >= 100) {
        hubLoadTimerRef.current = window.setTimeout(() => {
          hubLoadTimerRef.current = 0
          setLoadProgress(null)
        }, 900)
      }
    })
    const offStart = runtime.EventsOn('ai:chat-start', (payload) => {
      if (!acceptsPayload(payload)) return
      commitLiveSpoken()
      cancelStreamFlush()
      cancelThinkPaint()
      const liveThought = stripThinkMarkup(String(streamBufRef.current.reasoning || '')).trim()
      setStreamTools((prev) => freezeLiveThought(prev, liveThought, true) as Message[])
      streamBufRef.current.reasoning = ''
      streamBufRef.current.content = ''
      streamAssistantRef.current = null
      setStreamAssistant(null)
      streamStartRef.current = performance.now()
      setLiveTokS(0)
      setStatus((prev) => (/^reintentando/i.test(String(prev).trim()) ? prev : 'Generando…'))
      const seed = {
        id: tempId('stream'),
        role: 'assistant' as const,
        content: '',
        reasoning: '',
        created_at: new Date().toISOString(),
      }
      streamAssistantRef.current = seed
      setStreamAssistant(seed)
    })
    const offTool = runtime.EventsOn('ai:tool-step', (payload) => {
      if (!acceptsPayload(payload)) return
      const name = String(payload?.name || 'tool')
      const title = String(payload?.title || name)
      const content = stripThinkMarkup(String(payload?.content || ''))
      const details = String(payload?.details || '')
      const preview = String(payload?.preview || '').trim()
      const rawStepImages = Array.isArray(payload?.images) ? (payload?.images as unknown[]) : []
      const stepImages = rawStepImages.filter((item): item is string => typeof item === 'string' && item.startsWith('data:image/'))
      const liveThought = stripThinkMarkup(String(streamBufRef.current.reasoning || '')).trim()
      const spoken = name === 'thought'
        ? ''
        : stripThinkMarkup(streamBufRef.current.content || streamAssistantRef.current?.content || '').trim()
      if (spoken) commitLiveSpoken()
      setStreamTools((prev) => {
        const running = prev.find((item) => item.id === 'tool-running')
        const runningDiff = String(running?.details || '').includes('@@')
          ? String(running?.details)
          : (() => {
            const blob = [running?.content, running?.details].filter(Boolean).join('\n')
            const idx = blob.search(/^@@/m)
            return idx >= 0 ? blob.slice(idx) : ''
          })()
        let rest = freezeLiveThought(prev, liveThought, false) as Message[]
        if (name === 'thought' && rest.some((item) => item.tool_name === name && item.content === content)) {
          return rest
        }
        rest = rest.filter((item) => item.id !== 'tool-thinking' && item.id !== 'tool-running')
        const mergedDetails = details || runningDiff || undefined
        const rawImages = Array.isArray(payload?.images) ? (payload?.images as unknown[]) : []
        const images = rawImages.filter((item): item is string => typeof item === 'string' && item.startsWith('data:image/'))
        rest.push({
          id: tempId('tool'),
          role: 'tool',
          content,
          details: mergedDetails,
          preview: preview || undefined,
          tool_name: name,
          tool_title: title,
          images: images.length ? images : undefined,
          created_at: new Date().toISOString(),
        })
        return rest
      })
      // «Lo que ve Estarus»: cada captura nueva alimenta el panel derecho. Solo
      // lo trae al frente la primera del turno (R33); el resto no persigue al
      // usuario ni lo persigue si él lo cerró.
      if (stepImages.length) {
        setLiveCaptures((prev) => pushLiveCapture(prev, { src: stepImages[0], title, at: new Date().toISOString() }))
        if (!liveViewAutoOpenedRef.current) {
          liveViewAutoOpenedRef.current = true
          setLiveViewOpen(true)
        }
      }
      if (name !== 'thought') {
        streamBufRef.current.content = ''
        setStreamAssistant((prev) => {
          if (!prev?.content) return prev
          const next = { ...prev, content: '' }
          streamAssistantRef.current = next
          return next
        })
        setStatus(preview ? `${title}: ${preview}` : (title || 'Ejecutando herramienta…'))
      }
    })
    const offToolProgress = runtime.EventsOn('ai:tool-progress', (payload) => {
      if (!acceptsPayload(payload) || cancelPaintRef.current) return
      const name = String(payload?.name || 'write_file')
      const path = String(payload?.path || '')
      const preview = String(payload?.preview || '')
      const draft = Boolean(payload?.draft)
      const leaf = path.split(/[/\\]/).pop() || path
      setStreamTools((prev) => {
        const body = path ? `Ruta: ${path}` : 'Escribiendo…'
        const row = {
          id: 'tool-running',
          role: 'tool' as const,
          content: body,
          details: preview || undefined,
          preview: leaf || undefined,
          tool_name: name,
          tool_title: (name === 'edit_file' || name === 'apply_patch' ? 'Editando' : 'Creando'),
          created_at: new Date().toISOString(),
          running: true,
          draft,
        }
        const idx = prev.findIndex((item) => item.id === 'tool-running')
        if (idx >= 0) {
          const next = [...prev]
          next[idx] = row
          return next
        }
        return [...prev, row]
      })
      if (leaf) setStatus(draft ? `Borrador · ${leaf}` : leaf)
    })
    const offToolEvent = runtime.EventsOn('ai:tool-event', (payload) => {
      if (!acceptsPayload(payload)) return
      const p = payload as { phase?: string; name?: string; title?: string; preview?: string } | undefined
      const phase = String(p?.phase || '')
      if (phase !== 'start') return
      const name = String(p?.name || 'tool')
      const title = String(p?.title || name)
      const preview = String(p?.preview || '').trim()
      setStatus(preview ? `${title}: ${preview}` : `${title}…`)
    })
    const offReasoning = runtime.EventsOn('ai:chat-reasoning-delta', (payload) => {
      if (!acceptsPayload(payload) || cancelPaintRef.current) return
      const delta = stripThinkMarkup(payload?.delta || '')
      const replace = Boolean(payload?.replace)
      if (!delta && !replace) return
      const prev = streamBufRef.current.reasoning || ''
      const provisional = /^(Pensando|El modelo está trabajando|Generando)/i.test(prev.trim())
      const incoming = delta.trim()
      let text = stripThinkMarkup(replace || provisional ? delta : prev + delta)
      if (replace && !incoming) {
        text = prev
      } else if (replace && prev.length > 40 && incoming.length < Math.max(12, prev.length * 0.4) && !prev.includes(incoming)) {
        text = prev
      }
      streamBufRef.current.reasoning = text
      scheduleThinkPaint()
    })
    const offDelta = runtime.EventsOn('ai:chat-delta', (payload) => {
      if (!acceptsPayload(payload) || cancelPaintRef.current) return
      const delta = stripThinkMarkup(payload?.delta || '')
      const replace = Boolean(payload?.replace)
      if (!delta && !replace) return
      if (replace && !delta.trim()) {
        commitLiveSpoken()
      }
      // Anti-doble y anti-alineado: el motor a veces re-emite un bloque que ya
      // está en el búfer (reintentos/continuaciones) — se descarta; y si la
      // re-emisión trae el texto completo sin bandera replace, el delta pasa a
      // ser el búfer (si no, el texto viejo se pegaría dos veces).
      const prev = streamBufRef.current.content || streamAssistantRef.current?.content || ''
      streamBufRef.current.content = mergeBufferedDelta(prev, delta, replace)
      scheduleStreamFlush()
    })
    const offDone = runtime.EventsOn('ai:chat-done', (payload) => {
      if (!acceptsPayload(payload)) return
      if (cancelPaintRef.current) {
        // Turno detenido por el usuario: ignoramos el cierre tardío del motor.
        streamBufRef.current.content = ''
        streamBufRef.current.reasoning = ''
        return
      }
      cancelStreamFlush()
      cancelThinkPaint()
      paintLiveThought()
      const content = typeof payload?.content === 'string' ? payload.content : undefined
      const liveThought = stripThinkMarkup(String(streamBufRef.current.reasoning || '')).trim()
      setStreamTools((prev) => freezeLiveThought(prev, liveThought, false) as Message[])
      streamBufRef.current.reasoning = ''
      if (content != null && isCancelRecapMessage(content)) {
        streamBufRef.current.content = ''
        setStreamAssistant(null)
        setStatus('')
        return
      }
      if (content != null && content.trim()) {
        // No duplicar si el búfer ya traía el bloque final del motor.
        const done = content.trim()
        streamBufRef.current.content = streamBufRef.current.content.includes(done)
          ? streamBufRef.current.content
          : done
      }
      flushStreamBuf()
      setStatus('')
    })
    const offHeartbeat = runtime.EventsOn('ai:chat-heartbeat', (payload) => {
      if (!acceptsPayload(payload)) return
      setStatus((status) => {
        const current = String(status || '').trim()
        if (/^reintentando/i.test(current)) return status
        return 'Sigue trabajando…'
      })
    })
    const offStatus = runtime.EventsOn('ai:chat-status', (payload) => {
      if (!acceptsPayload(payload)) return
      const message = String(payload?.message || '').trim()
      if (!message) return
      setStatus(message)
      // Keep status out of the thinking transcript — only model reasoning deltas belong there.
    })
    const offStats = runtime.EventsOn('ai:chat-stats', (payload) => {
      if (!acceptsPayload(payload)) return
      const tps = Number(payload?.tokens_per_second ?? 0)
      if (tps > 0) {
        setLiveTokS(tps)
        setLiveTokEstimated(payload?.tokens_estimated !== false)
      }
    })
    const offSync = runtime.EventsOn('cowork:sync', () => {
      const id = sessionIdRef.current
      if (!id) return
      void bridge()?.GetCoworkSession?.(id).then((loaded) => {
        // El sync puede llegar tarde y de otro chat: solo hidratamos si el
        // usuario sigue viendo la sesión que pedimos (misma guarda que 2635).
        if (!loaded || sessionIdRef.current !== id) return
        const live = streamBufRef.current.content || streamAssistantRef.current?.content || ''
        const extras = [
          ...turnAsidesRef.current,
          ...streamToolsRef.current.filter((item) => item.role === 'assistant'),
        ]
        setSession(mergeLiveAssistantIntoSession(loaded, live, extras))
      }).catch(() => undefined)
    })
    const offApprove = runtime.EventsOn('agent:tool-approval', (payload) => {
      if (!acceptsPayload(payload)) return
      setPendingTool({
        id: String(payload?.id || ''),
        name: String(payload?.name || 'tool'),
        title: String(payload?.title || payload?.name || 'Herramienta'),
        paths: Array.isArray(payload?.paths) ? payload.paths.map(String) : [],
        summary: String(payload?.summary || ''),
        session_id: String(payload?.session_id || ''),
      })
      // La tarjeta de aprobación vive dentro del chat: si el usuario está en
      // otra vista, lo traemos aquí para que el agente no quede esperando.
      if (!visibleRef.current) onNavigate('home')
    })
    const offAsk = runtime.EventsOn('ai:ask-question', (payload) => {
      if (!acceptsPayload(payload)) return
      const raw = payload as unknown as Record<string, unknown>
      const options = Array.isArray(raw.options)
        ? raw.options.map((opt) => {
            const item = (opt || {}) as Record<string, unknown>
            return { label: String(item.label || 'Opcion'), description: String(item.description || '') }
          })
        : []
      setPendingAsk({
        session_id: String(raw.session_id || ''),
        question: String(raw.question || ''),
        options,
        multiSelect: Boolean(raw.multiSelect),
      })
      // A diferencia de la aprobación de herramientas, la pregunta NO secuestra
      // la navegación: si el usuario está en otra vista, espera en el chat.
    })
    const offTurnStart = runtime.EventsOn('cowork:turn-start', (payload) => {
      const sessionID = String(payload?.session_id || '')
      if (sessionID && sessionIdRef.current && sessionID !== sessionIdRef.current) return
      expectedTurnRef.current = String(payload?.turn_id || '')
    })
    const offTurn = runtime.EventsOn('cowork:turn-done', (payload) => {
      const id = String(payload?.session_id || '')
      const turnId = String(payload?.turn_id || '')
      const error = String(payload?.error || '')
      const waiter = turnWaitRef.current
      if (waiter && (!waiter.sessionId || waiter.sessionId === id) &&
        (!waiter.turnId || !turnId || waiter.turnId === turnId)) {
        turnWaitRef.current = null
        waiter.resolve(error)
      }
      if (id && sessionIdRef.current && id !== sessionIdRef.current) return
      if (turnId && expectedTurnRef.current && turnId !== expectedTurnRef.current) return
      lastTurnRef.current = { sessionId: id, turnId, error }
    })
    return () => {
      cancelStreamFlush()
      cancelThinkPaint()
      // R68: el temporizador de carga no sobrevive al desmontaje.
      if (hubLoadTimerRef.current) window.clearTimeout(hubLoadTimerRef.current)
      hubLoadTimerRef.current = 0
      offLoad?.()
      offStart?.()
      offTool?.()
      offToolProgress?.()
      offToolEvent?.()
      offReasoning?.()
      offDelta?.()
      offDone?.()
      offHeartbeat?.()
      offStatus?.()
      offStats?.()
      offSync?.()
      offApprove?.()
      offAsk?.()
      offTurnStart?.()
      offTurn?.()
    }
  }, [])

  useEffect(() => {
    let cancelled = false
    const applySession = (loaded: Session, workingDir?: string, note?: string) => {
      void persistLiveTranscriptRef.current()
      writeComposerDraft(sessionIdRef.current, promptRef.current)
      captureThreadScroll(sessionIdRef.current)
      setSession(loaded)
      setTurnClock({ start: 0, end: 0 })
      rememberActiveSession(loaded.id)
      setPendingUser(null)
      // R28: una aprobación/ask pendiente del chat del que venimos no puede
      // quedar colgada en el chat nuevo (allí confunde y puede responderse
      // contra la sesión equivocada). Ambas llevan ya dueño (session_id en el
      // payload del evento, vía emitTurnEvent): la propia de la sesión que se
      // abre sobrevive al back-and-forth, la ajena se quita. Los eventos de
      // otras sesiones ya se filtran por acceptsTurnEvent.
      setPendingTool((prev) => (prev && prev.session_id === loaded.id ? prev : null))
      setPendingAsk((prev) => (prev && prev.session_id === loaded.id ? prev : null))
      setEditingMessage(null)
      setStreamAssistant(null)
      setStreamTools([])
      setTurnAsides([])
      turnAsidesRef.current = []
      // R50: el búfer del directo es del chat que se estaba viendo. «cowork:sync»
      // hidrata leyendo streamBufRef.content, así que un sync del destino
      // (sesiones compartidas que emiten sync) le sumaría el texto pendiente
      // del origen al mensaje de B. Se limpia junto con streamTools.
      streamBufRef.current.content = ''
      streamBufRef.current.reasoning = ''
      // R45: «Lo que ve Estarus» es el escenario del turno, no del historial
      // de la app. Las capturas del chat que se deja atrás no tienen sitio en
      // el nuevo (las del destino se mezclarían con las ajenas) y el panel
      // abierto arrastraría el espejo equivocado: se limpia y se cierra.
      setLiveCaptures([])
      setLiveViewOpen(false)
      stopVoice() // R48: el dictado del chat que se deja atrás no escribe aquí
      // Cambio de sesión: el destino remoto pendiente del chat del que venimos
      // tampoco vale para esta; se pide en esta sesión si el usuario lo quiere.
      pendingRemoteRef.current = null
      setRemotePending(false)
      // R29: el banner «apagón» (interruptedTurn) sale del journal global en
      // boot, pero lo recuperable es lo de SU sesión: al abrir otra se quita
      // (Descartar desde allí tocaría el chat equivocado); al volver a la suya
      // sigue vivo. La «cancelado» ya tiene dueño en needs_resume (abajo).
      setInterruptedTurn((prev) => (prev && prev.session_id === loaded.id ? prev : null))
      setPrompt(readComposerDraft(loaded.id))
      setError('')
      if (loaded.needs_resume) {
        setCanceledTurn({ session_id: loaded.id, workspace: workingDir || undefined })
      } else {
        setCanceledTurn(null)
      }
      if (note) setStatus(note)
      // R66: el chip adjunto es del composer, no de la sesión; en el cambio
      // se vacía entero (ambas rutas, haya carpeta en la sesión o no), como
      // hace startFreshChat (:2076) — señal de la intención. Antes solo se
      // recortaban las carpetas y el archivo suelto sobrevivía al destino.
      setAttachments([])
      // Carpeta por sesión (0.1.30): manda la de la propia conversación; el
      // workingDir del proyecto solo aplica si la sesión no tiene la suya. El
      // backend valida que exista — si no, el chip queda vacío y el turno
      // corre sin carpeta (nada que el usuario no haya elegido).
      const folder = (loaded.workspace_root || workingDir || '').trim()
      if (folder) {
        // R49: el bridge valida la carpeta y devuelve tarde; con dos switches
        // rápidos, la promesa de A no puede estampar su carpeta sobre el chip
        // de B. Solo pinta si seguimos en la sesión que la disparó.
        void bridge()?.SetSessionWorkspaceRoot?.(loaded.id, folder)
          .then(() => {
            if (sessionIdRef.current === loaded.id) setWorkspaceRoot(folder)
          })
          .catch(() => {
            if (sessionIdRef.current === loaded.id) setWorkspaceRoot('')
          })
      } else {
        setWorkspaceRoot('')
      }
    }

    const boot = async () => {
      if (resumeWorkingDir && !resumeSessionId) {
        // Chat nuevo con la carpeta del proyecto: el backend valida que exista.
        void bridge()?.SetAgentWorkspaceRoot?.(resumeWorkingDir)
          .then(() => setWorkspaceRoot(resumeWorkingDir))
          .catch(() => undefined)
        // R66: misma regla que en applySession — al montar otra conversación
        // el chip pendiente del chat anterior no tiene sitio aquí.
        setAttachments([])
        setStatus('Carpeta de trabajo lista')
        resumeCbRef.current?.()
      }
      if (!resumeSessionId) return
      const resumeKey = `${resumeSessionId}::${resumeNonce}`
      if (bootedResumeRef.current === resumeKey) return
      bootedResumeRef.current = resumeKey
      try {
        const loaded = await bridge()?.GetCoworkSession?.(resumeSessionId)
        if (!cancelled && loaded) {
          applySession(loaded, resumeWorkingDir, 'Conversación retomada')
          activeSessionCbRef.current?.(loaded.id)
        }
      } catch (reason) {
        if (!cancelled) setError(formatUserError(reason))
      } finally {
        resumeCbRef.current?.()
      }
    }
    void boot()
    return () => { cancelled = true }
  }, [resumeSessionId, resumeWorkingDir, resumeNonce])

  useEffect(() => {
    if (session?.id) {
      rememberActiveSession(session.id)
      activeSessionCbRef.current?.(session.id)
    }
  }, [session?.id])

  // Volver a un chat con una aprobación pendiente (emitida estando en otro
  // chat): repintamos la tarjeta; si nadie la atiende, el agente queda
  // colgado hasta el auto-denegar de 10 minutos del backend.
  useEffect(() => {
    const id = session?.id || ''
    if (!id || pendingTool) return
    void bridge()
      ?.PendingAgentToolApproval?.(id)
      .then((pending) => {
        // R65: la consulta puede aterrizar después de haber cambiado de chat;
        // la tarjeta de A no debe emergir sobre el chat B.
        if (pending && pending.id && sessionIdRef.current === id) {
          setPendingTool({
            id: pending.id,
            name: pending.name || 'tool',
            title: pending.title || pending.name || 'Herramienta',
            paths: Array.isArray(pending.paths) ? pending.paths.map(String) : [],
            summary: String(pending.summary || ''),
          })
        }
      })
      .catch(() => undefined)
  }, [session?.id, visible, pendingTool])

  useEffect(() => {
    // Progreso de la preparación del modelo (descarga ~148 MB) para el dictado.
    // Es un evento global del puente (sin session_id), así que escucha aparte
    // del filtro de turnos del chat.
    const runtime = wailsRuntime()
    if (!runtime?.EventsOn) return
    const off = runtime.EventsOn('video:transcription', (payload) => {
      const stage = String((payload as { stage?: string })?.stage || '')
      const percent = Number((payload as { percent?: number })?.percent)
      if (stage === 'download' && Number.isFinite(percent)) setVoiceProgress(percent)
      else if (stage === 'ready' || stage === 'error') setVoiceProgress(-1)
    })
    return () => { off?.() }
  }, [])

  useEffect(() => () => {
    // Dictado: si el chat se cierra a media grabación, suelta el micro ya y
    // corta el callback de onstop para que no escriba en este chat muerto.
    micCancelRef.current = true
    const recorder = recorderRef.current
    recorderRef.current = null
    if (recorder && recorder.state !== 'inactive') {
      recorder.onstop = null
      recorder.stop()
    }
    micStreamRef.current?.getTracks().forEach((track) => track.stop())
    micStreamRef.current = null
  }, [])

  useEffect(() => {
    if (!attachOpen) return
    const onPointer = (event: MouseEvent) => {
      const target = event.target
      if (!(target instanceof Node)) return
      if (attachWrapRef.current?.contains(target) || attachMenuRef.current?.contains(target)) return
      setAttachOpen(false)
    }
    document.addEventListener('mousedown', onPointer)
    return () => document.removeEventListener('mousedown', onPointer)
  }, [attachOpen])

  useEffect(() => {
    if (!permissionOpen) return
    const onPointer = (event: MouseEvent) => {
      const node = permissionWrapRef.current
      if (!node) return
      if (event.target instanceof Node && !node.contains(event.target)) setPermissionOpen(false)
    }
    document.addEventListener('mousedown', onPointer)
    return () => document.removeEventListener('mousedown', onPointer)
  }, [permissionOpen])

  useEffect(() => {
    if (!session?.permission) return
    setPermission(normalizePermission(session.permission))
  }, [session?.id, session?.permission])

  const applyPermission = async (mode: PermissionMode) => {
    setPermission(mode)
    localStorage.setItem('estarus_permission', mode)
    setPermissionOpen(false)
    if (!session?.id) return
    const sid = session.id
    try {
      const updated = await bridge()?.SetCoworkSessionPermission?.(sid, mode)
      if (updated && sessionIdRef.current === sid) setSession(updated) // R47
    } catch {
      /* keep local preference */
    }
  }

  const toggleReasoning = () => {
    const next = !reasoningEnabled
    setReasoningEnabled(next)
    void bridge()?.SetChatReasoningEnabled?.(next)
      .then((state) => {
        if (typeof state?.enabled === 'boolean') setReasoningEnabled(state.enabled)
      })
      .catch(() => setReasoningEnabled(!next))
  }

  const toggleWebSearch = () => {
    const next = !webEnabled
    setWebEnabled(next)
    void bridge()?.SetWebSearchEnabled?.(next)
      .then((state) => {
        if (typeof state?.enabled === 'boolean') setWebEnabled(state.enabled)
      })
      .catch(() => setWebEnabled(!next))
  }

  const toggleEdits = () => {
    const next = !editsEnabled
    setEditsEnabled(next)
    void bridge()?.SetEditsEnabled?.(next)
      .then((state) => {
        if (typeof state?.enabled === 'boolean') setEditsEnabled(state.enabled)
      })
      .catch(() => setEditsEnabled(!next))
  }

  const captureThreadScroll = (sessionId?: string | null) => {
    const node = threadRef.current
    const id = (sessionId || '').trim()
    if (!node || !id) return
    const distance = node.scrollHeight - node.scrollTop - node.clientHeight
    writeThreadScroll(id, {
      top: node.scrollTop,
      stick: stickToBottomRef.current || distance <= 40,
      height: node.scrollHeight,
    })
  }

  const restoreThreadScroll = (sessionId: string) => {
    const node = threadRef.current
    if (!node) return
    const saved = readThreadScroll(sessionId)
    restoringScrollRef.current = true
    if (saved?.stick) {
      stickToBottomRef.current = true
      node.scrollTop = node.scrollHeight
      if (showJumpDownRef.current) setShowJumpDown(false)
    } else if (saved) {
      stickToBottomRef.current = false
      const max = Math.max(0, node.scrollHeight - node.clientHeight)
      node.scrollTop = Math.min(Math.max(0, saved.top), max)
      syncJumpFromDistance(node.scrollHeight - node.scrollTop - node.clientHeight)
    } else {
      stickToBottomRef.current = true
      node.scrollTop = node.scrollHeight
      if (showJumpDownRef.current) setShowJumpDown(false)
    }
    restoringScrollRef.current = false
  }

  const scrollThreadToBottom = (smooth = true) => {
    const node = threadRef.current
    if (!node) return
    stickToBottomRef.current = true
    node.scrollTo({ top: node.scrollHeight, behavior: smooth ? 'smooth' : 'auto' })
    if (showJumpDownRef.current) setShowJumpDown(false)
  }

  // Follow the bottom only while the user is already pinned there.
  // Never re-force stick=true from streaming/thinking growth.
  const pinThreadIfStuck = () => {
    const node = threadRef.current
    if (!node || !stickToBottomRef.current || restoringScrollRef.current) return
    if (performance.now() < userScrollLockUntilRef.current) return
    node.scrollTop = node.scrollHeight
    if (showJumpDownRef.current) setShowJumpDown(false)
  }

  const detachThreadStick = () => {
    stickToBottomRef.current = false
    userScrollLockUntilRef.current = performance.now() + 1200
    if (!showJumpDownRef.current) setShowJumpDown(true)
  }

  const syncJumpFromDistance = (distance: number) => {
    if (distance <= 40) {
      stickToBottomRef.current = true
      if (showJumpDownRef.current) setShowJumpDown(false)
      return
    }
    if (distance >= 88) {
      stickToBottomRef.current = false
      if (!showJumpDownRef.current) setShowJumpDown(true)
    }
  }

  const provider = resolveChatProvider(localAI)
  const motorReady = provider === 'centralita'
    ? Boolean(localAI?.centralita_configured)
    : provider === 'estarus'
      ? Boolean(localAI?.estarus_running && localAI.active_model)
      : Boolean(localAI?.lmstudio_running && localAI.active_model)
  const activeModel = localAI?.active_model || ''
  const modelLabel = provider === 'centralita'
    ? (localAI?.centralita_display_name || localAI?.assigned_chip || 'Centralita')
    : (activeModel ? activeModel.split(/[/\\]/).pop() || activeModel : 'Sin modelo')
  const chipLabel = !localAI
    ? 'Conectando…'
    : hubBusy
    ? (loadProgress?.message ? `Cargando… ${Math.round(loadProgress.percent || 0)}%` : 'Cargando modelo…')
    : `${provider === 'centralita'
      ? (localAI?.centralita_configured ? modelLabel : 'Centralita')
      : (activeModel ? modelLabel : 'Sin modelo')}`
  const folderChipName = workspaceRoot ? baseName(workspaceRoot) : ''
  const composerPlaceholder = sessionMode === 'agent'
    ? '¿Qué hacemos…?'
    : '¿Cómo puedo ayudarte hoy?'
  const adminSeat = isAdmin || localAI?.account_role === 'admin'
  // tok/s SOLO en vivo: valor real de la generación en curso. Al terminar el
  // turno liveTokS vuelve a 0 y la pastilla muestra «… tok/s» en vez de
  // quedarse enganchada a la velocidad de la respuesta anterior.
  const showTokS = adminPrefs.showToksIndicator && adminSeat
  const displayTokS = sending ? liveTokS : 0
  const thinkingLiveText = sending ? 'El modelo está trabajando…' : ''
  // Allow send if a model is chosen; we'll auto-load it if the server isn't up yet.
  const canSend = Boolean(prompt.trim()) && !sending && !hubBusy && !pendingTool && (
    provider === 'centralita' ? Boolean(localAI?.centralita_configured) : Boolean(activeModel)
  )
  const threadHasTools = streamTools.length > 0 || (session?.messages || []).some((item) => item.role === 'tool')
  const liveSpeech = stripThinkMarkup(streamAssistant?.content || '').trim()
  const speechAlreadyInTimeline = Boolean(
    liveSpeech && streamTools.some((item) => item.role === 'assistant' && item.content === liveSpeech),
  )
  const messages = [
    ...(session?.messages || []).map((item) => (
      item.role === 'assistant' && threadHasTools ? { ...item, reasoning: '' } : item
    )),
    ...(pendingUser ? [pendingUser] : []),
    ...streamTools,
    // El inglés del harness no llega al chat, ni a retazos: si lo que va
    // formándose es el principio de un marcador, se espera a que la frase se
    // complete (isMidTurnSpokenAside la caza entera) antes de decidir.
    ...(liveSpeech && !speechAlreadyInTimeline && !isMidTurnSpokenAside(liveSpeech) && !startsLikeFormingAside(liveSpeech) ? [{ ...streamAssistant!, reasoning: '' }] : []),
  ].filter((item) => {
    if (item.role === 'assistant' && isCancelRecapMessage(item.content)) return false
    if (item.role === 'user' && isHiddenContinuePrompt(item.content)) return false
    return true
  })
  const hasThread = messages.length > 0 || sending || streamTools.length > 0 || turnAsides.length > 0

  useEffect(() => {
    if (!visible) return
    // Instant pin while stuck — include reasoning growth so "pensamiento" follows
    // only if the user is already at the bottom.
    const id = window.requestAnimationFrame(() => pinThreadIfStuck())
    return () => window.cancelAnimationFrame(id)
  }, [
    session?.messages?.length,
    pendingUser?.id,
    streamAssistant?.content,
    streamAssistant?.content?.length,
    streamTools.length,
    turnAsides.length,
    thinkingLiveText,
    sending,
    visible,
  ])

  useEffect(() => {
    if (visible) return
    void persistLiveTranscriptRef.current()
  }, [visible])

  useEffect(() => {
    const node = threadRef.current
    if (!node || !hasThread) return
    const pin = () => pinThreadIfStuck()
    const mo = new MutationObserver(() => {
      window.requestAnimationFrame(pin)
    })
    mo.observe(node, { childList: true, subtree: true, characterData: true })
    const ro = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(() => pin()) : null
    ro?.observe(node)
    return () => {
      mo.disconnect()
      ro?.disconnect()
    }
  }, [hasThread, session?.id])

  useEffect(() => {
    const id = session?.id
    if (!id || !hasThread) return
    restoringScrollRef.current = true
    stickToBottomRef.current = false
    let cancelled = false
    let raf2 = 0
    const raf1 = window.requestAnimationFrame(() => {
      raf2 = window.requestAnimationFrame(() => {
        if (cancelled) return
        restoreThreadScroll(id)
      })
    })
    return () => {
      cancelled = true
      window.cancelAnimationFrame(raf1)
      window.cancelAnimationFrame(raf2)
      captureThreadScroll(id)
      // Si el cleanup nos cogió antes del segundo rAF, el flag NO había vuelto
      // a bajar (solo lo baja restoreThreadScroll) y dejaba sordos a
      // pinThreadIfStuck/onScroll. Cada instancia del efecto es la dueña.
      restoringScrollRef.current = false
    }
  }, [hasThread, session?.id])

  useEffect(() => {
    const node = threadRef.current
    if (!node || !hasThread) {
      setShowJumpDown(false)
      return
    }
    const onScroll = () => {
      if (restoringScrollRef.current) return
      const distance = node.scrollHeight - node.scrollTop - node.clientHeight
      if (distance >= 88) userScrollLockUntilRef.current = performance.now() + 1200
      syncJumpFromDistance(distance)
      window.clearTimeout(threadScrollTimerRef.current)
      threadScrollTimerRef.current = window.setTimeout(() => {
        captureThreadScroll(sessionIdRef.current)
      }, 140)
    }
    onScroll()
    node.addEventListener('scroll', onScroll, { passive: true })
    const onPointerDown = () => {
      const distance = node.scrollHeight - node.scrollTop - node.clientHeight
      if (distance >= 88) detachThreadStick()
    }
    node.addEventListener('pointerdown', onPointerDown)
    const onHoldThread = () => {
      // Keep the toggle under the pointer; jump-down appears only if we actually leave the bottom.
      stickToBottomRef.current = false
      userScrollLockUntilRef.current = performance.now() + 1600
    }
    node.addEventListener(HOLD_THREAD_EVENT, onHoldThread)
    return () => {
      node.removeEventListener('scroll', onScroll)
      node.removeEventListener('pointerdown', onPointerDown)
      node.removeEventListener(HOLD_THREAD_EVENT, onHoldThread)
      window.clearTimeout(threadScrollTimerRef.current)
    }
  }, [hasThread, session?.id])

  // Wheel on side margins / empty chat chrome scrolls the thread (LocalStudio-style).
  useEffect(() => {
    const root = workspaceRef.current
    const thread = threadRef.current
    if (!root || !thread || !hasThread) return

    const scrollableSelf = (target: EventTarget | null) => {
      const el = target instanceof Element ? target : null
      return el?.closest?.('.code-window-body, .diff-body, .tool-card pre, .activity-body, textarea, .new-composer, .new-chats-menu') as HTMLElement | null
    }

    const canScroll = (pane: HTMLElement, deltaY: number) => {
      if (pane.scrollHeight <= pane.clientHeight + 1) return false
      if (deltaY < 0) return pane.scrollTop > 0
      return pane.scrollTop + pane.clientHeight < pane.scrollHeight - 1
    }

    const onWheel = (event: WheelEvent) => {
      if (event.ctrlKey) return
      const pane = scrollableSelf(event.target)
      if (pane && canScroll(pane, event.deltaY)) {
        // Inner pane (Pensó, código, diff) is scrolling — don't yank the thread.
        if (event.deltaY < 0) detachThreadStick()
        return
      }
      // Forward to thread when over side gutters or when nested pane is exhausted.
      const overThread = thread.contains(event.target as Node)
      if (!overThread || pane) {
        event.preventDefault()
        // Scrolling up detaches stick immediately so growth won't yank the view.
        if (event.deltaY < 0) detachThreadStick()
        thread.scrollTop += event.deltaY
        const distance = thread.scrollHeight - thread.scrollTop - thread.clientHeight
        syncJumpFromDistance(distance)
      } else if (event.deltaY < 0) {
        detachThreadStick()
      }
    }

    root.addEventListener('wheel', onWheel, { passive: false })
    return () => root.removeEventListener('wheel', onWheel)
  }, [hasThread, session?.id])

  useEffect(() => {
    const node = threadRef.current
    if (!node || !hasThread) return
    const onPointer = (event: Event) => {
      const target = event.target as HTMLElement | null
      const pane = target?.closest?.('.code-window-body, .diff-body, .tool-card pre, .activity-body') as HTMLElement | null
      if (!pane) return
      const wheel = event as WheelEvent
      if (typeof wheel.deltaY === 'number' && wheel.deltaY < 0) {
        detachThreadStick()
      }
    }
    node.addEventListener('wheel', onPointer, { passive: true, capture: true })
    return () => {
      node.removeEventListener('wheel', onPointer, true)
    }
  }, [hasThread, session?.id])

  const contextWindow = useMemo(() => {
    if (provider === 'centralita') {
      const found = (localAI?.models || []).find((item) => item.key === activeModel)
      return found?.context_length || localAI?.applied_context || localAI?.hub_context || 131072
    }
    if (provider === 'estarus') {
      // In automatic mode the engine picks the window, so the requested value
      // would compress the conversation far too early.
      if (localAI?.applied_context) return localAI.applied_context
      const modelMax = (localAI?.estarus_models || localAI?.models || []).find((item) => item.key === activeModel)?.context_length
      return localAI?.hub_context || modelMax || 4096
    }
    const found = (localAI?.lmstudio_models || localAI?.models || []).find((item) => item.key === activeModel)
    return found?.context_length || localAI?.hub_context || 8192
  }, [provider, localAI, activeModel])
  const contextUsed = useMemo(() => {
    return estimateThreadTokens(messages) + estimateTokens(prompt)
  }, [messages, prompt])
  const contextPct = contextWindow > 0 ? Math.min(100, Math.round((contextUsed / contextWindow) * 100)) : 0

  const ensureMotorReady = async () => {
    const api = bridge()
    if (!api) throw new Error('No hay conexión con Estarus. Reabre la aplicación.')
    let state = await api.GetLocalAIState()
    if (state) setLocalAI(state)
    const currentProvider = resolveChatProvider(state)
    if (currentProvider === 'centralita' || shouldPreferCentralita(state)) {
      if (!state?.centralita_configured) {
        throw new Error('La Centralita no está configurada. Indica la URL en ajustes del Hub.')
      }
      if (state?.active_provider !== 'centralita') {
        const switched = await api.SetAIProvider?.('centralita')
        if (switched) {
          state = switched
          setLocalAI(switched)
        }
      }
      if (!state?.active_model) {
        await api.SyncSparkAccount?.().catch(() => undefined)
        state = await api.GetLocalAIState()
        if (state) setLocalAI(state)
      }
      return state
    }
    const model = state?.active_model || ''
    if (!model) {
      throw new Error('Elige un modelo en Modelos (abajo a la derecha).')
    }
    if (currentProvider === 'estarus') {
      if (state?.estarus_running) return state
      setHubBusy(true)
      setModelsOpen(true)
      setLoadProgress({ percent: 4, message: 'Cargando modelo seleccionado…' })
      setStatus('Cargando modelo seleccionado…')
      try {
        const ctx = state?.hub_context || 4096
        const layers = state?.hub_gpu_layers ?? -1
        const next = await api.StartEstarusAIServer?.(model, ctx, layers)
        if (next) {
          setLocalAI(next)
          return next
        }
        throw new Error('No se pudo cargar el modelo Estarus.')
      } finally {
        setHubBusy(false)
        setLoadProgress(null)
      }
    }
    if (state?.lmstudio_running) return state
    setHubBusy(true)
    setStatus('Iniciando LM Studio…')
    try {
      const started = await api.StartLMStudioServer()
      if (started) setLocalAI(started)
      const ctx = Math.min(state?.hub_context || 8192, 262144)
      const loaded = await api.LoadLMStudioModel(model, ctx)
      if (loaded) {
        setLocalAI(loaded)
        return loaded
      }
      throw new Error('No se pudo cargar el modelo en LM Studio.')
    } finally {
      setHubBusy(false)
    }
  }

  const ensureSession = async (title: string) => {
    if (session) return session
    const existingId = sessionIdRef.current
    if (existingId) {
      try {
        const loaded = await bridge()?.GetCoworkSession?.(existingId)
        if (loaded) {
          setSession(loaded)
          rememberActiveSession(loaded.id)
          return loaded
        }
      } catch {
        /* create a new session below */
      }
    }
    const api = bridge()
    let created: Session | null | undefined
    if (sessionMode === 'agent') {
      created = api?.CreateNuevoSession
        ? await api.CreateNuevoSession(title)
        : await api?.CreateCoworkSession(title, permission)
      if (created && created.mode !== 'agent') {
        created = await api?.SetCoworkSessionMode?.(created.id, 'agent') || created
      }
      if (created && !(created.tools && created.tools.length > 0)) {
        created = await api?.SetCoworkSessionTools?.(created.id, ALWAYS_ON_TOOLS) || created
      }
      if (created) {
        // Taller termina la tarea solo (modo Objetivo siempre activo); el modo
        // plan se aplica si el chip está encendido — sin ello la intención se
        // perdía y el chip se desactivaba sólo al primer mensaje.
        created = await api?.SetCoworkSessionGoalMode?.(created.id, true) || created
        created = await api?.SetCoworkSessionPlanMode?.(created.id, planMode) || created
      }
    } else {
      created = await api?.CreateCoworkSession(title, permission)
      if (created && created.mode !== 'chat') {
        created = await api?.SetCoworkSessionMode?.(created.id, 'chat') || created
      }
      // Con «Buscar en internet» ON, el chat lleva SOLO herramientas web
      // (el backend las ejecuta sin shell ni archivos).
      if (created) {
        created = await api?.SetCoworkSessionTools?.(created.id, webEnabled ? WEB_CHAT_TOOLS : []) || created
      }
    }
    if (!created) return null
    setSession(created)
    rememberActiveSession(created.id)
    return created
  }

  const abortActiveTurn = () => {
    turnWaitRef.current?.resolve('generación detenida')
    turnWaitRef.current = null
    lastTurnRef.current = null
    expectedTurnRef.current = ''
    cancelPaintRef.current = true
    // R53: el turno muere en el acto. Primero se cosecha lo dicho (la nota
    // de abajo), y solo entonces se apaga el timer/raf del directo y del
    // «Pensó» — sin esa llave, un timer a mitad de espera arrastra el texto
    // del chat viejo al journal/pantalla que toque después.
    const body = stripThinkMarkup(streamBufRef.current.content || streamAssistantRef.current?.content || '').trim()
    cancelStreamFlush()
    cancelThinkPaint()
    streamBufRef.current.content = ''
    streamBufRef.current.reasoning = ''
    // El turno muere: las tarjetas pendientes ya no tienen quién las resuelva.
    setPendingTool(null)
    setPendingAsk(null)
    // R52: detener esta ventana cancela el turno de ESTA sesión (la ranura y
    // el journal del chat que el usuario tiene delante). Solo cuando la
    // ventana no tiene sesión se cae al espejo global.
    {
      const sid = sessionIdRef.current || session?.id || ''
      const stop = sid
        ? bridge()?.CancelCoworkGenerationFor?.(sid)
        : bridge()?.CancelCoworkGeneration?.()
      void stop?.catch(() => undefined)
    }
    if (body && !isCancelRecapMessage(body) && !isMidTurnSpokenAside(body) && !turnAsidesRef.current.some((item) => item.content === body)) {
      const note = {
        id: tempId('aside'),
        role: 'assistant' as const,
        content: body,
        created_at: new Date().toISOString(),
      }
      const next = [...turnAsidesRef.current, note]
      turnAsidesRef.current = next
      setTurnAsides(next)
      // La última frase dicha tiene que quedarse en el hilo visible, no solo
      // en el canal de persistencia (si no, al Detener desaparece en el acto).
      const merged = streamToolsRef.current.some((item) => item.role === 'assistant' && item.content === body)
        ? streamToolsRef.current
        : [...streamToolsRef.current, note]
      streamToolsRef.current = stopRunningRows(merged)
      setStreamTools(streamToolsRef.current)
    } else {
      // Sin nueva narración: al menos las filas «running» (Pensó/Borrador) no
      // tienen que seguir girando sobre un turno ya muerto.
      streamToolsRef.current = stopRunningRows(streamToolsRef.current)
      setStreamTools(streamToolsRef.current)
    }
    // La narración dicha antes de abortar no se pierde: se la traga el journal,
    // no la ventana de Acciones.
    void persistLiveTranscriptRef.current()
    setSending(false)
    setLiveTokS(0)
    setTurnClock((clock) => (clock.start && !clock.end ? { start: clock.start, end: Date.now() } : clock))
    setStreamAssistant(null)
  }

  const startFreshChat = async (force = false) => {
    if (sendingRef.current && !force) {
      setFreshChatConfirm(true)
      return
    }
    if (sendingRef.current && force) abortActiveTurn()
    setFreshChatConfirm(false)
    await persistLiveTranscriptRef.current()
    writeComposerDraft(sessionIdRef.current, promptRef.current)
    captureThreadScroll(sessionIdRef.current)
    // R53: en un chat nuevo no puede quedar ninguna escritura diferida del
    // directo (timer/raf del flush, «Pensó» en espera, buffer y burbuja en
    // vuelo) — incluso cuando se entra sin turno que abortar.
    cancelStreamFlush()
    cancelThinkPaint()
    streamBufRef.current.content = ''
    streamBufRef.current.reasoning = ''
    streamAssistantRef.current = null
    setSession(null)
    setTurnClock({ start: 0, end: 0 })
    setPendingUser(null)
    // R28: ninguna aprobación/pregunta del chat que se deja atrás puede seguir
    // viva en la pantalla de un chat nuevo (mismo criterio que applySession).
    setPendingTool(null)
    setPendingAsk(null)
    setEditingMessage(null)
    setStreamAssistant(null)
    setStreamTools([])
    setTurnAsides([])
    turnAsidesRef.current = []
    // R45: igual que applySession — en un chat nuevo no hay escenario del
    // turno que enseñar, y el panel abierto traería las capturas del viejo.
    setLiveCaptures([])
    setLiveViewOpen(false)
    stopVoice() // R48: el chat nuevo no tiene dictado a mitad de frase
    // El «Taller remoto en espera» del chat viejo no puede viajar al nuevo:
    // si no, el chip dice «en espera» y el primer mensaje se va al otro PC.
    pendingRemoteRef.current = null
    setRemotePending(false)
    // Chat nuevo de verdad: barra vacía y cajón «sin guardar» limpio.
    clearComposerDraft(null)
    setPrompt('')
    setAttachments([])
    setError('')
    setStatus('')
    setSessionMode('chat')
    setPlanMode(false)
    setWorkspaceRoot('')
    setShowJumpDown(false)
    setCanceledTurn(null)
    // R29: en un chat nuevo no hay «apagón» que recuperar: el registro vale
    // para la sesión vieja y no es visible aquí (Descartar desde esta pantalla
    // tocaría el chat equivocado).
    setInterruptedTurn(null)
    stickToBottomRef.current = true
    rememberActiveSession('')
    bootedResumeRef.current = ''
    activeSessionCbRef.current?.('')
  }

  useEffect(() => {
    if (resetToken === resetSeenRef.current) return
    resetSeenRef.current = resetToken
    if (resumeSessionId) return
    void startFreshChat()
  }, [resetToken, resumeSessionId])

  useEffect(() => {
    const onChatsChanged = () => {
      const id = sessionIdRef.current
      if (!id) return
      void bridge()?.ListCoworkSessions?.().then((list) => {
        if (!Array.isArray(list)) return
        if (!list.some((item) => item.id === id)) {
          if (sendingRef.current) return
          void startFreshChat()
        }
      }).catch(() => undefined)
    }
    const onRenamed = (event: Event) => {
      const detail = (event as CustomEvent<{ id?: string; title?: string }>).detail
      if (!detail?.id || !detail.title) return
      setSession((prev) => (prev && prev.id === detail.id ? { ...prev, title: detail.title! } : prev))
    }
    window.addEventListener('estarus-chats-changed', onChatsChanged)
    window.addEventListener('estarus-chat-renamed', onRenamed as EventListener)
    return () => {
      window.removeEventListener('estarus-chats-changed', onChatsChanged)
      window.removeEventListener('estarus-chat-renamed', onRenamed as EventListener)
    }
  }, [])

  const projectTitleFromPrompt = (text: string) => {
    const clean = text.replace(/\s+/g, ' ').trim()
    if (clean.length <= 48) return clean || 'Nuevo chat'
    return `${clean.slice(0, 45)}…`
  }

  const addPaths = (paths: string[], kind: 'folder' | 'file') => {
    const next = paths.filter(Boolean).map((path) => ({ kind, path, name: baseName(path) }))
    if (!next.length) return
    setAttachments((prev) => {
      const seen = new Set(prev.map((item) => item.path.toLowerCase()))
      return [...prev, ...next.filter((item) => !seen.has(item.path.toLowerCase()))]
    })
    if (kind === 'file') {
      for (const item of next) {
        if (!/\.(png|jpe?g|gif|webp|bmp|svg)$/i.test(item.name)) continue
        void bridge()?.ReadMediaDataURL?.(item.path).then((url) => {
          if (!url) return
          setAttachments((prev) => prev.map((entry) => (
            entry.path === item.path ? { ...entry, previewUrl: url, label: entry.label || 'image' } : entry
          )))
        }).catch(() => undefined)
      }
      void bridge()?.ClassifyFiles?.(paths.filter(Boolean)).then((results) => {
        if (!results?.length) return
        const byPath = new Map(results.map((item) => [item.path.toLowerCase(), item]))
        setAttachments((prev) => prev.map((item) => {
          if (item.kind !== 'file') return item
          const hit = byPath.get(item.path.toLowerCase())
            || [...byPath.entries()].find(([key]) => key.endsWith(item.name.toLowerCase()) || item.path.toLowerCase().endsWith(key))?.[1]
          if (!hit?.label) return item
          return { ...item, label: hit.label, description: hit.description || hit.label }
        }))
      }).catch(() => undefined)
    }
  }

  const attachPastedImage = async (file: File) => {
    const dataURL = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader()
      reader.onload = () => resolve(typeof reader.result === 'string' ? reader.result : '')
      reader.onerror = () => reject(new Error('no se pudo leer la imagen'))
      reader.readAsDataURL(file)
    })
    if (!dataURL.startsWith('data:image/')) return
    const saved = await bridge()?.SavePastedImage?.(dataURL)
    if (!saved) return
    setAttachments((prev) => {
      if (prev.some((item) => item.path.toLowerCase() === saved.toLowerCase())) {
        return prev.map((entry) => (
          entry.path === saved ? { ...entry, previewUrl: entry.previewUrl || dataURL, label: entry.label || 'image' } : entry
        ))
      }
      return [...prev, {
        kind: 'file' as const,
        path: saved,
        name: baseName(saved),
        previewUrl: dataURL,
        label: 'image',
      }]
    })
  }

  const pickFolder = async () => {
    setAttachOpen(false)
    try {
      let path = await bridge()?.PickAndSetAgentWorkspaceRoot?.()
      if (!path) {
        path = await bridge()?.PickWorkingFolder?.()
        if (path) await bridge()?.SetAgentWorkspaceRoot?.(path)
      }
      if (path) {
        setWorkspaceRoot(path)
        // Chat existente: la carpeta queda atada a ESA conversación.
        const sid = (session?.id || sessionIdRef.current || '').trim()
        if (sid) void bridge()?.SetSessionWorkspaceRoot?.(sid, path).catch(() => undefined)
        setStatus('Carpeta de trabajo lista')
      }
    } catch (reason) {
      setError(formatUserError(reason))
    }
  }

  const ensureWorkspaceFolder = async (): Promise<string> => {
    // Solo cuenta la carpeta elegida para ESTA conversación (chip o atada a
    // la sesión). Sin ella se pide al usuario: nunca se reutiliza en silencio
    // la última carpeta global (p. ej. basuron… de un turno anterior).
    const root = workspaceRoot.trim()
    if (root) return root
    try {
      let path = await bridge()?.PickAndSetAgentWorkspaceRoot?.()
      if (!path) {
        path = await bridge()?.PickWorkingFolder?.()
        if (path) await bridge()?.SetAgentWorkspaceRoot?.(path)
      }
      if (path) {
        setWorkspaceRoot(path)
        const sid = (session?.id || sessionIdRef.current || '').trim()
        if (sid) void bridge()?.SetSessionWorkspaceRoot?.(sid, path).catch(() => undefined)
        setStatus('Carpeta de trabajo lista')
        return path
      }
    } catch (reason) {
      setError(formatUserError(reason))
    }
    return ''
  }

  const applySessionMode = async (mode: SessionMode) => {
    if (mode === 'agent') {
      const root = await ensureWorkspaceFolder()
      if (!root) {
        setError('Elige una carpeta de trabajo para usar Taller.')
        return
      }
    }
    setSessionMode(mode)
    if (!session?.id) return
    const sid = session.id
    try {
      let updated = await bridge()?.SetCoworkSessionMode?.(sid, mode)
      if (mode === 'agent') {
        updated = await bridge()?.SetCoworkSessionTools?.(sid, ALWAYS_ON_TOOLS) || updated
        if (permission === 'ask') {
          setPermission('project')
          localStorage.setItem('estarus_permission', 'project')
          updated = await bridge()?.SetCoworkSessionPermission?.(sid, 'project') || updated
        }
      } else {
        updated = await bridge()?.SetCoworkSessionTools?.(sid, webEnabled ? WEB_CHAT_TOOLS : []) || updated
      }
      // R47: son puentes largos (varias llamadas); si el usuario saltó de
      // chat, la respuesta de A no puede estampar la cabecera de A sobre B.
      if (updated && sessionIdRef.current === sid) setSession(updated)
    } catch (reason) {
      setError(formatUserError(reason))
    }
  }

  const resumeInterruptedTurn = async () => {
    if (!interruptedTurn) return
    // R67: los bridges de reanudación pueden tardar; si por el camino el
    // usuario abre otro chat, la continuación no puede secuestrarlo (arrastrar
    // su vista y lanzarle un turno que no pidió). La guarda es sobre el chat
    // de origen, capturado antes del primer await.
    const from = sessionIdRef.current
    try {
      if (interruptedTurn.workspace) {
        // Carpeta por sesión: el backend valida que exista antes de atarla.
        const ok = await bridge()?.SetSessionWorkspaceRoot?.(interruptedTurn.session_id || '', interruptedTurn.workspace)
          .then(() => true).catch(() => false)
        if (ok && sessionIdRef.current === from) setWorkspaceRoot(interruptedTurn.workspace)
      }
      if (interruptedTurn.session_id) {
        const loaded = await bridge()?.GetCoworkSession?.(interruptedTurn.session_id)
        if (loaded && sessionIdRef.current === from) {
          setSession(loaded)
          sessionIdRef.current = loaded.id
          rememberActiveSession(loaded.id)
        }
      }
      if (sessionIdRef.current !== from) return
      setSessionMode('agent')
      const pathBit = interruptedTurn.target_file ? ` Archivo: ${interruptedTurn.target_file}.` : ''
      const how = interruptedTurn.continue_marker
        ? ' Sigue desde el marcador CONTINUE. No empieces de cero.'
        : ' Revisa el archivo en disco y continúa desde el estado actual. No empieces de cero.'
      const msg = `La tarea anterior se interrumpió por un cierre inesperado.${pathBit}${how}`
      setCanceledTurn(null)
      await bridge()?.DismissInterruptedTurn?.()
      await runSubmit(msg, true)
    } catch (reason) {
      setError(formatUserError(reason))
    }
  }

  const resumeCanceledTurn = async () => {
    const sid = (canceledTurn?.session_id || session?.id || sessionIdRef.current || '').trim()
    const folder = (canceledTurn?.workspace || workspaceRoot || '').trim()
    // R67: misma guarda que en resumeInterruptedTurn.
    const from = sessionIdRef.current
    try {
      if (folder && sid) {
        // Carpeta por sesión: el backend valida que exista antes de atarla.
        const ok = await bridge()?.SetSessionWorkspaceRoot?.(sid, folder)
          .then(() => true).catch(() => false)
        if (ok && sessionIdRef.current === from) setWorkspaceRoot(folder)
      }
      if (sid) {
        const loaded = await bridge()?.GetCoworkSession?.(sid)
        if (loaded && sessionIdRef.current === from) {
          setSession(loaded)
          sessionIdRef.current = loaded.id
          rememberActiveSession(loaded.id)
        }
      }
      if (sessionIdRef.current !== from) return
      setCanceledTurn(null)
      await bridge()?.DismissIncompleteCoworkTurn?.(sid)
      await runSubmit('', true, true)
    } catch (reason) {
      setError(formatUserError(reason))
    }
  }

  const togglePlanMode = async () => {
    if (sessionMode !== 'agent') return
    const next = !planMode
    setPlanMode(next)
    if (!session?.id) return
    const sid = session.id
    try {
      const updated = await bridge()?.SetCoworkSessionPlanMode?.(sid, next)
      if (updated && sessionIdRef.current === sid) setSession(updated) // R47
    } catch (reason) {
      setPlanMode(!next)
      setError(formatUserError(reason))
    }
  }

  const toggleShareToGroup = async () => {
    if (!session?.id) return
    const sid = session.id
    try {
      const next = !(session.shared)
      const updated = await bridge()?.ShareCoworkSessionToGroup?.(sid, next)
      if (updated && sessionIdRef.current === sid) setSession(updated) // R47
      setStatus(next ? 'Chat añadido al grupo (sync experimental).' : 'Chat quitado del grupo.')
    } catch (reason) {
      setError(formatUserError(reason))
    }
  }

  const ingestLocalFiles = async (files: File[]) => {
    for (const file of files) {
      const nativePath = String((file as File & { path?: string }).path || '').trim()
      if (file.type.startsWith('image/') && !nativePath) {
        await attachPastedImage(file)
        continue
      }
      if (nativePath) {
        addPaths([nativePath], 'file')
        continue
      }
      if (file.type.startsWith('image/')) {
        await attachPastedImage(file)
      }
    }
  }

  const pickFiles = async () => {
    setAttachOpen(false)
    try {
      const paths = await bridge()?.PickWorkspaceFiles?.()
      if (paths?.length) addPaths(paths, 'file')
    } catch (reason) {
      setError(formatUserError(reason))
    }
  }

  // Dictado del chat (Whisper local): para y suelta el micrófono sin dejar
  // rastro. R48 sigue vigente: es una sesión del chat, no de la app — al
  // cambiar de conversación o desmontar se apaga para que el trozo final no
  // escriba en el compositor del chat nuevo.
  const stopVoice = (options?: { send?: boolean }) => {
    const recorder = recorderRef.current
    micCancelRef.current = !options?.send
    micSendRef.current = Boolean(options?.send)
    micTokenRef.current += 1 // invalida un prepareAndCapture en vuelo
    if (recorder && recorder.state !== 'inactive') {
      recorder.stop() // el onstop recoge el blob y lanza la transcripción
    } else {
      micStreamRef.current?.getTracks().forEach((track) => track.stop())
      micStreamRef.current = null
      recorderRef.current = null
      micChunksRef.current = []
      micSendRef.current = false
      setVoiceStage('off')
    }
  }

  const appendDictated = (text: string) => {
    const said = text.trim()
    if (!said) return
    setPrompt((prev) => (prev.trim() ? `${prev.trim()} ${said}` : said))
  }

  const startVoiceCapture = async (stream: MediaStream) => {
    micStreamRef.current = stream
    micChunksRef.current = []
    micCancelRef.current = false
    const mimeType = MediaRecorder.isTypeSupported('audio/webm;codecs=opus') ? 'audio/webm;codecs=opus' : ''
    let recorder: MediaRecorder
    try {
      recorder = mimeType ? new MediaRecorder(stream, { mimeType }) : new MediaRecorder(stream)
    } catch {
      stream.getTracks().forEach((track) => track.stop())
      micStreamRef.current = null
      setVoiceStage('off')
      setError('No se pudo grabar el audio. Prueba con el micrófono del sistema o escríbeme el mensaje.')
      return
    }
    recorder.ondataavailable = (event) => {
      if (event.data.size > 0) micChunksRef.current.push(event.data)
    }
    recorder.onstop = () => {
      const chunks = micChunksRef.current
      micChunksRef.current = []
      stream.getTracks().forEach((track) => track.stop())
      micStreamRef.current = null
      recorderRef.current = null
      const cancelled = micCancelRef.current
      micCancelRef.current = false
      const shouldSend = micSendRef.current
      micSendRef.current = false
      if (cancelled) {
        setVoiceStage('off')
        return
      }
      const blob = new Blob(chunks, { type: chunks[0]?.type || 'audio/webm' })
      if (!blob.size) {
        setVoiceStage('off')
        return
      }
      setVoiceStage('transcribing')
      const reader = new FileReader()
      reader.onerror = () => {
        setVoiceStage('off')
        setError('No se pudo leer la grabación. Inténtalo otra vez.')
      }
      reader.onload = async () => {
        const dataUrl = String(reader.result || '')
        const base64 = dataUrl.slice(dataUrl.indexOf(',') + 1)
        let said = ''
        try {
          const result = await bridge()?.TranscribeAudio?.({
            audio_base64: base64, file_name: 'dictado.webm', language: 'es',
          })
          said = (result?.text || '').trim()
          if (said) appendDictated(said)
          else setError('No se ha entendido nada. ¿Lo intentamos otra vez?')
        } catch (reason) {
          setError(formatUserError(reason))
        } finally {
          setVoiceStage('off')
          // «Enviar dictado»: al terminar de transcribir, sale solo. Se lee el
          // compositor por ref porque setPrompt es asíncrono.
          if (said && shouldSend) void runSubmit(promptRef.current.trim() || undefined)
        }
      }
      reader.readAsDataURL(blob)
    }
    recorderRef.current = recorder
    recorder.start(250)
    setVoiceStage('recording')
    setError('')
  }

  const prepareAndCapture = async () => {
    const attempt = ++micTokenRef.current
    setVoiceStage('preparing')
    setVoiceProgress(-1)
    try {
      const status = await bridge()?.GetTranscriptionStatus?.()
      if (!status?.ready) {
        await bridge()?.InstallTranscriptionModel?.() // emite video:transcription con el %, 0 si no
      }
      const stream = await navigator.mediaDevices.getUserMedia({
        audio: { echoCancellation: true, noiseSuppression: true },
      })
      if (attempt !== micTokenRef.current) {
        // El usuario canceló (o reinició) mientras se preparaba: fuera micro.
        stream.getTracks().forEach((track) => track.stop())
        return
      }
      await startVoiceCapture(stream)
    } catch (reason) {
      micStreamRef.current?.getTracks().forEach((track) => track.stop())
      micStreamRef.current = null
      setVoiceStage('off')
      const name = (reason as { name?: string })?.name
      setError(name === 'NotAllowedError'
        ? 'Dame permiso de micrófono para poder dictar (Windows → Configuración → Privacidad → Micrófono).'
        : formatUserError(reason) || 'El micrófono no está disponible ahora mismo.')
    }
  }

  const toggleVoice = () => {
    if (voiceStage === 'transcribing') return
    if (voiceStage !== 'off') {
      stopVoice()
      return
    }
    if (!navigator.mediaDevices?.getUserMedia || typeof MediaRecorder === 'undefined') {
      setError('Este equipo no tiene micrófono disponible. Escríbeme el mensaje directamente.')
      return
    }
    void prepareAndCapture()
  }

  const runSubmit = async (textOverride?: string, forceAgent = false, silentContinue = false) => {
    let text = silentContinue ? 'continuar' : (textOverride ?? prompt).trim()
    if ((!silentContinue && !text) || sending || pendingTool) return

    // Modo edición: el texto nuevo REESCRIBE un mensaje anterior y el turno se
    // reejecuta desde ahí (el transcript rebobina; nada se añade al final).
    if (!silentContinue && editingMessage && session) {
      const target = editingMessage
      const newText = text.trim()
      if (!newText) return
      // R30: lo enviado sustituye al borrador; el texto «en reserva» de la
      // edición ya no tiene destino (cancelar ya no existe tras enviar).
      preEditDraftRef.current = null
      setPrompt('')
      clearComposerDraft(session.id)
      setEditingMessage(null)
      setAttachments([])
      await rerunTurn(session, () => bridge()?.EditCoworkMessageAndRerun?.(session.id, target.id, newText))
      return
    }

    // Comandos "/": los built-ins se procesan localmente (sin modelo); los
    // custom se expenden y se manda como prompt al modelo.
    if (!silentContinue && !forceAgent && text.startsWith('/')) {
      let cmdSession = session
      if (!cmdSession) {
        cmdSession = await ensureSession('Comandos')
        if (cmdSession) setSession(cmdSession)
      }
      const slashSid = cmdSession?.id || sessionIdRef.current || ''
      const slash = await bridge()?.RunSlashCommand?.(slashSid, text)
      // R64: el comando puede tardar; si el usuario se fue a otro chat, la
      // continuación no debe escribir la sesión vieja sobre el chat nuevo ni
      // vaciar el borrador que se está tecleando ahí.
      const hereNow = sessionIdRef.current === slashSid
      if (slash) {
        if (hereNow) setPrompt('')
        clearComposerDraft(slashSid)
        if (slash.kind === 'new') {
          onNewChat?.()
          return
        }
        if (slash.kind === 'builtin' || slash.kind === 'unknown') {
          if (!hereNow) return
          setPendingUser(null)
          if (slash.session?.messages) {
            setSession(slash.session)
            setStreamTools([])
            setStatus('')
          } else {
            setStatus(slash.text || '')
          }
          return
        }
        if (slash.kind === 'prompt' && slash.prompt) {
          if (!hereNow) return
          text = slash.prompt
        }
      }
    }

    if (provider !== 'centralita' && !activeModel) {
      setError('Elige un modelo en Modelos (abajo a la derecha).')
      return
    }
    const usingAgent = forceAgent || sessionMode === 'agent'
    if (usingAgent) {
      const root = await ensureWorkspaceFolder()
      if (!root) {
        setError('Elige una carpeta de trabajo para usar Taller.')
        return
      }
    }
    setCanceledTurn(null)
    setSending(true)
    setTurnClock((clock) => (silentContinue && clock.start
      ? { start: clock.start, end: 0 }
      : { start: Date.now(), end: 0 }))
    setError('')
    const fileAttachments = attachments.filter((item) => item.kind !== 'folder')
    const attachmentNote = fileAttachments.length
      ? `\n\n[Contexto adjunto]\n${fileAttachments.map((item) => {
        if (item.label) return `- Archivo: ${item.path} (tipo: ${item.label}${item.description ? ` · ${item.description}` : ''})`
        return `- Archivo: ${item.path}`
      }).join('\n')}`
      : ''
    const fullPrompt = text + attachmentNote
    const optimistic: Message = {
      id: tempId('local'),
      role: 'user',
      content: text,
      created_at: new Date().toISOString(),
    }
    if (!silentContinue) {
      setPendingUser(optimistic)
      clearComposerDraft(session?.id)
      setPrompt('')
      setAttachments([])
    } else {
      setPendingUser(null)
    }
    cancelStreamFlush()
    cancelThinkPaint()
    thinkPaintRef.current.last = 0
    streamBufRef.current = { content: '', reasoning: '', raf: 0, timer: 0, lastFlush: 0 }
    streamAssistantRef.current = null
    setStreamAssistant(null)
    setStreamTools([])
    setTurnAsides([])
    turnAsidesRef.current = []
    setStatus('Pensando…')
    await new Promise<void>((resolve) => {
      requestAnimationFrame(() => requestAnimationFrame(() => resolve()))
    })

    try {
      if (!silentContinue) {
        // El orquestador (abrir módulos, crear proyecto, mapa comercial) SOLO
        // decide en el primer mensaje de un chat nuevo: con una conversación
        // en curso el mensaje SIEMPRE va al modelo — un «busca el error» o un
        // «en local» dentro de una charla no puede secuestrar el envío
        // navegando a otra pantalla (bug 0.1.30 del mapa comercial).
        const freshChat = !session?.id || !(session.messages && session.messages.length > 0)
        const intent = freshChat
          ? await bridge()?.ResolveOrchestratorIntent?.(text)
          : null
        if (intent?.action === 'leads_search' && intent.leads) {
          sessionStorage.setItem('estarus_leads_pending', JSON.stringify({
            terms: intent.leads.terms,
            location: intent.leads.location,
            radiusKm: intent.leads.radius_km || 10,
            autoStart: intent.leads.auto_start !== false,
          }))
          setPendingUser(null)
          setStreamTools([])
          setStatus(intent.reply)
          onNavigate('leads')
          return
        }
        if (intent?.action === 'create_project' && intent.project) {
          const created = await bridge()?.CreateProject?.({
            name: intent.project.name,
            description: intent.project.description,
            accent: 'violet',
            modules: ['leads', 'ai'],
            notes: '',
          })
          if (created) onFocusProject(created.id)
          setPendingUser(null)
          setStreamTools([])
          setStatus(intent.reply)
          onNavigate('projects')
          return
        }
        if (intent?.action === 'navigate' && intent.page && intent.page !== 'home' && intent.page !== 'ai') {
          setPendingUser(null)
          setStreamTools([])
          setStatus(intent.reply)
          // S2: los renombres de páginas legadas van por la tabla única de core.
          onNavigate(normalizeLegacyPage(intent.page) ?? intent.page)
          return
        }
      }

      await deliverAgentTurn(text, fullPrompt, permission, usingAgent, silentContinue)
    } catch (reason) {
      const message = formatUserError(reason)
      if (/generación detenida|context canceled|cancelled/i.test(message)) {
        setStatus('Detenido')
        setError('')
      } else {
        const quota = /cuota|quota_exceeded|\b429\b/i.test(message)
        setError(quota
          ? (message.includes('Cuota') ? message : `Cuota de tokens agotada. ${message}`)
          : message)
        setStatus('')
      }
    } finally {
      setSending(false)
      setLiveTokS(0)
      setTurnClock((clock) => (clock.start && !clock.end ? { start: clock.start, end: Date.now() } : clock))
    }
  }

  const deliverAgentTurn = async (text: string, fullPrompt: string, mode: PermissionMode, usingAgent = false, silentContinue = false) => {
    const isFirstMessage = !silentContinue && !session?.messages?.length
    await ensureMotorReady()

    let activeSessionId = session?.id || sessionIdRef.current || ''
    // Se pone a true en cuanto el backend acepta el mensaje (quedó persistido);
    // el catch lo consulta para no devolver el texto al composer.
    let turnStarted = false
    try {
      const current = await ensureSession(projectTitleFromPrompt(text))
      if (!current) throw new Error('No se pudo crear la sesión.')
      activeSessionId = current.id
      rememberActiveSession(current.id)
      clearComposerDraft(current.id)

      // Taller remoto pedido antes de crear el chat: se aplica ahora, que ya hay id.
      const pendingWorkshop = pendingRemoteRef.current
      if (pendingWorkshop && !current.ssh_target) {
        const fn = bridge()?.SetSessionRemoteTarget
        if (!fn) {
          setError('Falta el puente del taller remoto: este mensaje irá en este PC.')
        } else {
          try {
            const remoteSet = await fn(current.id, pendingWorkshop.hostID, pendingWorkshop.dir)
            // R63: el puente puede tardar; si el usuario cambió de chat por el
            // camino, el taller del mensaje viejo no debe rotular al chat nuevo.
            if (remoteSet && sessionIdRef.current === current.id) {
              setSession(remoteSet)
              if (parseRemoteTarget(remoteSet.ssh_target)?.dir) {
                rememberRemoteDir(pendingWorkshop.hostID, parseRemoteTarget(remoteSet.ssh_target)!.dir)
              }
            }
          } catch (reason) {
            setError(`El chat se queda en este PC: ${formatUserError(reason)}`)
          }
        }
        pendingRemoteRef.current = null
        setRemotePending(false)
      }

      const folder = workspaceRoot.trim() || ''
      // Carpeta por sesión (0.1.30): se ata a ESTA conversación. Sin carpeta
      // elegida el turno corre sin carpeta y ningún prompt menciona rutas. El
      // default global se mantiene solo para paneles y automatizaciones.
      if (folder) {
        try {
          await bridge()?.SetSessionWorkspaceRoot?.(current.id, folder)
        } catch {
          /* la carpeta ya no existe: turno sin carpeta, sin rutas en el prompt */
        }
        void bridge()?.SetAgentWorkspaceRoot?.(folder).catch(() => undefined)
      }

      if (isFirstMessage) {
        void (async () => {
          try {
            const linked = await bridge()?.EnsureProjectForSession?.(
              current.id,
              projectTitleFromPrompt(text),
              folder,
            ) || await bridge()?.CreateProject?.({
              name: projectTitleFromPrompt(text),
              description: 'Conversación iniciada desde Nuevo',
              accent: 'violet',
              modules: ['ai', 'home'],
              notes: '',
              session_id: current.id,
              working_dir: folder,
            })
            if (linked?.id) onFocusProject(linked.id)
          } catch (reason) {
            console.warn('No se pudo vincular el proyecto a la sesión', reason)
          }
        })()
      }

      if (usingAgent || sessionMode === 'agent') {
        if (!(current.tools && current.tools.length > 0)) {
          try {
            const withTools = await bridge()?.SetCoworkSessionTools?.(current.id, ALWAYS_ON_TOOLS)
            // R27: los awaits del arranque pueden durar segundos; si el usuario
            // navegó a otro chat, el resultado del chat viejo no puede pintarse.
            if (withTools && sessionIdRef.current === current.id) setSession(withTools)
          } catch {
            /* keep going with existing tools */
          }
        }
        if (current.mode !== 'agent') {
          try {
            const switched = await bridge()?.SetCoworkSessionMode?.(current.id, 'agent')
            if (switched && sessionIdRef.current === current.id) setSession(switched)
          } catch { /* ignore */ }
        }
      } else {
        if (current.tools && current.tools.length > 0) {
          try {
            const cleared = await bridge()?.SetCoworkSessionTools?.(current.id, [])
            if (cleared && sessionIdRef.current === current.id) setSession(cleared)
          } catch { /* ignore */ }
        }
        if (current.mode !== 'chat') {
          try {
            const switched = await bridge()?.SetCoworkSessionMode?.(current.id, 'chat')
            if (switched && sessionIdRef.current === current.id) setSession(switched)
          } catch { /* ignore */ }
        }
      }

      lastTurnRef.current = null
      expectedTurnRef.current = ''
      cancelPaintRef.current = false
      liveViewAutoOpenedRef.current = false // R33: auto-abrir vale una vez por turno
      const started = silentContinue
        ? await bridge()?.ResumeCanceledCoworkTurn?.(current.id)
        : await bridge()?.SendCoworkMessage(current.id, fullPrompt, mode)
      if (started) {
        turnStarted = true
        if (started.active_turn_id) expectedTurnRef.current = started.active_turn_id
        // R27: el await de Send/Resume pudo durar; no devolver al usuario al
        // chat viejo con la cabecera del turno recién lanzado.
        if (sessionIdRef.current === current.id) setSession(started)
        if (!silentContinue) setPendingUser(null)
      }
      const turnId = expectedTurnRef.current
      let watchdog: number | undefined
      const turnP = new Promise<string>((resolve) => {
        const last = lastTurnRef.current
        if (last && last.sessionId === current.id && (!turnId || !last.turnId || last.turnId === turnId)) {
          lastTurnRef.current = null
          resolve(last.error)
          return
        }
        // Identidad propia del waiter: el watchdog solo actúa sobre ÉL, no
        // sobre otro turno que se hubiera registrado después en el ref.
        const me = { sessionId: current.id, turnId, resolve }
        turnWaitRef.current = me
        // Watchdog: si el evento cowork:turn-done se pierde (recarga, evento
        // caído), «sending» quedaría true para siempre. El backend es la
        // verdad: cuando ya no hay generación activa, soltamos la espera.
        const startedAt = Date.now()
        watchdog = window.setInterval(() => {
          const waiting = turnWaitRef.current
          if (waiting !== me || waiting.sessionId !== current.id) {
            window.clearInterval(watchdog)
            return
          }
          if (Date.now() - startedAt < 8000) return
          void bridge()
            ?.IsCoworkGenerating?.()
            .then((busy) => {
              if (!busy && turnWaitRef.current === me) {
                turnWaitRef.current = null
                resolve('')
              }
            })
            .catch(() => undefined)
        }, 4000)
      })
      let turnError: string
      try {
        turnError = await turnP
      } finally {
        window.clearInterval(watchdog)
      }
      if (turnError) throw new Error(turnError)
      const updated = await bridge()?.GetCoworkSession?.(current.id)
      if (updated) {
        const next = updated
        const frozen = freezeLiveThought(streamToolsRef.current, stripThinkMarkup(String(streamBufRef.current.reasoning || '')).trim(), false)
        const withCode = attachLiveFileDetails(next.messages || [], [...streamToolsRef.current, ...frozen])
        const leftover = leftoverLiveTimeline(frozen, { messages: withCode }) as Message[]
        setTurnAsides([])
        turnAsidesRef.current = []
        // Solo pintamos si el usuario sigue viendo ESTE chat: si cambió a otra
        // conversación durante el turno, no le pisamos el hilo con el de aquí.
        if (sessionIdRef.current === current.id) {
          setSession({
            ...next,
            messages: insertToolsBeforeLastAssistant(withCode, leftover),
          })
          setPendingUser(null)
          // R69: las cuatro escrituras son el espejo del chat VISIBLE, no del
          // turno que cierra. Con dos turnos concurrentes, si el usuario ya
          // está en otro chat, borrarlas desde esta continuación borra en
          // blanco el stream vivo del otro (que sigue soltando deltas). Al
          // cambiar de chat, applySession ya limpió y reconstruyó esto mismo
          // para el destino (R50), así que no hay nada huérfano al ignorar.
          setStreamAssistant(null)
          setStreamTools([])
          streamBufRef.current.content = ''
          streamAssistantRef.current = null
        }
      }
      if (sessionIdRef.current === current.id) setStatus('')
    } catch (reason) {
      // Keep transcript: reload persisted session (tools + recovery note) instead of wiping UI.
      setPendingUser(null)
      try {
        const loaded = activeSessionId ? await bridge()?.GetCoworkSession?.(activeSessionId) : null
        // Solo restauramos el hilo si el usuario sigue viendo ESTE chat (2635
        // y 2796 hacen lo mismo en sus caminos): si navegó durante el await,
        // no le traemos encima el transcript del turno viejo.
        if (loaded && sessionIdRef.current === activeSessionId) {
          const liveContent = stripThinkMarkup(streamBufRef.current.content || streamAssistantRef.current?.content || '').trim()
          const frozen = freezeLiveThought(streamToolsRef.current, stripThinkMarkup(String(streamBufRef.current.reasoning || '')).trim(), false)
          const extras = [
            ...turnAsidesRef.current,
            ...frozen.filter((item) => item.role === 'assistant'),
          ] as Message[]
          const kept = mergeLiveAssistantIntoSession(loaded, liveContent, extras)
          const withCode = attachLiveFileDetails(kept.messages || [], [...streamToolsRef.current, ...frozen])
          const leftover = leftoverLiveTimeline(frozen, { messages: withCode }) as Message[]
          setTurnAsides([])
          turnAsidesRef.current = []
          setSession({
            ...kept,
            messages: insertToolsBeforeLastAssistant(withCode, leftover),
          })
          setStreamTools([])
          setStreamAssistant(null)
        }
      } catch {
        setStreamTools((prev) => leftoverLiveTimeline(
          freezeLiveThought(prev, stripThinkMarkup(String(streamBufRef.current.reasoning || '')).trim(), false),
          null,
        ) as Message[])
      }
      if (!silentContinue) {
        // Solo devolvemos el texto al composer si el mensaje NO llegó a
        // persistirse (falló el propio envío). Si el turno empezó y falló a
        // mitad, el mensaje ya está en el transcript del backend: devolverlo
        // invitaría a reenviarlo duplicado.
        // R70: además solo si el usuario sigue en el chat del turno — la misma
        // llave que R64 fijó para los «/». Devolverlo al chat que está viendo
        // ahora (con su borrador en curso) borraría lo que está escribiendo.
        // El borrador se guarda SIEMPRE en la ranura del turno (el texto no se
        // pierde y espera al volver), pero el compositor solo se pinta si ese
        // chat sigue en pantalla.
        if (!turnStarted) {
          writeComposerDraft(activeSessionId, text)
          if (sessionIdRef.current === activeSessionId) setPrompt(text)
        }
      }
      throw reason
    }
  }

  /* ── editar mensaje / regenerar respuesta (paridad ZCode) ───────────── */

  // R30: al entrar en edición el compositor se llena con el mensaje, y el
  // efecto de volcado escribe eso en el borrador — el borrador original se
  // perdería si canceláramos leyendo del borrador. Guardamos el texto previo
  // de la edición aquí y se devuelve con cancelEditMessage (el envío, en
  // cambio, sí limpia: lo que estaba borrador ya no importa).
  const preEditDraftRef = useRef<string | null>(null)

  const beginEditMessage = (message: Message) => {
    if (sendingRef.current || !session) return
    setError('')
    setStatus('')
    preEditDraftRef.current = promptRef.current
    setEditingMessage({ id: message.id, text: message.content })
    setPrompt(message.content)
  }

  const cancelEditMessage = () => {
    setEditingMessage(null)
    const saved = preEditDraftRef.current
    preEditDraftRef.current = null
    setPrompt(saved ?? readComposerDraft(sessionIdRef.current || session?.id || ''))
  }

  // Corredor de reejecución: misma mecánica de espera/pintado que un envío
  // normal, pero el turno lo arranca un runner distinto (editar/regenerar).
  const rerunTurn = async (current: Session, runner: () => Promise<Session | null | undefined> | undefined) => {
    setError('')
    setStatus('')
    setSending(true)
    setTurnClock({ start: Date.now(), end: 0 })
    setCanceledTurn(null)
    setPendingUser(null)
    setTurnAsides([])
    turnAsidesRef.current = []
    cancelStreamFlush()
    cancelThinkPaint()
    streamBufRef.current = { content: '', reasoning: '', raf: 0, timer: 0, lastFlush: 0 }
    streamAssistantRef.current = null
    setStreamAssistant(null)
    setStreamTools([])
    try {
      lastTurnRef.current = null
      expectedTurnRef.current = ''
      cancelPaintRef.current = false
      liveViewAutoOpenedRef.current = false // R33: auto-abrir vale una vez por turno
      const started = await runner()
      if (started) {
        if (started.active_turn_id) expectedTurnRef.current = started.active_turn_id
        // R27: el await del runner puede durar; no devolver al usuario al chat
        // viejo con la cabecera del turno recién lanzado.
        if (sessionIdRef.current === current.id) setSession(started)
      }
      const turnId = expectedTurnRef.current
      let watchdog: number | undefined
      const turnP = new Promise<string>((resolve) => {
        const last = lastTurnRef.current
        if (last && last.sessionId === current.id && (!turnId || !last.turnId || last.turnId === turnId)) {
          lastTurnRef.current = null
          resolve(last.error)
          return
        }
        // Identidad propia del waiter (mismo criterio que en deliverAgentTurn).
        const me = { sessionId: current.id, turnId, resolve }
        turnWaitRef.current = me
        const startedAt = Date.now()
        watchdog = window.setInterval(() => {
          const waiting = turnWaitRef.current
          if (waiting !== me || waiting.sessionId !== current.id) {
            window.clearInterval(watchdog)
            return
          }
          if (Date.now() - startedAt < 8000) return
          void bridge()
            ?.IsCoworkGenerating?.()
            .then((busy) => {
              if (!busy && turnWaitRef.current === me) {
                turnWaitRef.current = null
                resolve('')
              }
            })
            .catch(() => undefined)
        }, 4000)
      })
      let turnError: string
      try {
        turnError = await turnP
      } finally {
        window.clearInterval(watchdog)
      }
      if (turnError) throw new Error(turnError)
      const updated = await bridge()?.GetCoworkSession?.(current.id)
      if (updated) {
        const frozen = freezeLiveThought(streamToolsRef.current, stripThinkMarkup(String(streamBufRef.current.reasoning || '')).trim(), false)
        const withCode = attachLiveFileDetails(updated.messages || [], [...streamToolsRef.current, ...frozen])
        const leftover = leftoverLiveTimeline(frozen, { messages: withCode }) as Message[]
        // R69: igual que en deliverAgentTurn — todo lo que pinta la pantalla
        // va bajo la guarda; al cambiar de chat, applySession reconstruyó el
        // espejo para el destino y esto ya no es del chat visible.
        if (sessionIdRef.current === current.id) {
          setTurnAsides([])
          turnAsidesRef.current = []
          setSession({
            ...updated,
            messages: insertToolsBeforeLastAssistant(withCode, leftover),
          })
          setStreamAssistant(null)
          setStreamTools([])
          streamBufRef.current.content = ''
          streamAssistantRef.current = null
        }
      }
      if (sessionIdRef.current === current.id) setStatus('')
    } catch (reason) {
      setError(formatUserError(reason))
      try {
        const loaded = await bridge()?.GetCoworkSession?.(current.id)
        if (loaded && sessionIdRef.current === current.id) setSession(loaded)
      } catch {
        /* el transcript persistido no pudo recargarse */
      }
    } finally {
      setSending(false)
      setLiveTokS(0)
      setTurnClock((clock) => (clock.start && !clock.end ? { start: clock.start, end: Date.now() } : clock))
    }
  }

  const regenerateLast = () => {
    const current = session
    if (!current || sendingRef.current) return
    void rerunTurn(current, () => bridge()?.RegenerateCoworkTurn?.(current.id))
  }

  const stopGeneration = () => {
    // La generación es global (un solo slot en el backend): solo Detener tiene
    // sentido si el turno en curso es el del chat que se está viendo; si no,
    // sería cancelar el turno de OTRO chat sin querer.
    const waiter = turnWaitRef.current
    if (waiter && waiter.sessionId !== (sessionIdRef.current || session?.id || '')) {
      // R32: antes esto era un return silencioso y el botón parecía «muerto»;
      // hay que decir dónde está el turno.
      setStatus('El turno en curso es de otro chat')
      return
    }
    if (pendingTool) {
      void bridge()?.ResolveAgentToolApproval?.(pendingTool.id, false).catch(() => undefined)
      setPendingTool(null)
    }
    if (pendingAsk) {
      setPendingAsk(null)
    }
    const liveThought = stripThinkMarkup(String(streamBufRef.current.reasoning || '')).trim()
    const spoken = stripThinkMarkup(streamBufRef.current.content || streamAssistantRef.current?.content || '').trim()
    const frozen = stopRunningRows(freezeLiveThought(streamToolsRef.current, liveThought, false) as Message[])
    streamToolsRef.current = frozen
    setStreamTools(frozen)
    if (spoken && !isCancelRecapMessage(spoken) && !isMidTurnSpokenAside(spoken) &&
      !turnAsidesRef.current.some((item) => item.content === spoken)) {
      const note = {
        id: tempId('aside'),
        role: 'assistant' as const,
        content: spoken,
        created_at: new Date().toISOString(),
      }
      const next = [...turnAsidesRef.current, note]
      turnAsidesRef.current = next
      setTurnAsides(next)
      // Iguala a commitLiveSpoken: la última frase se queda en el hilo visible
      // (con streamTools solo congelado, Detener la borraría del chat en vivo).
      if (!frozen.some((item) => item.role === 'assistant' && item.content === spoken)) {
        streamToolsRef.current = [...frozen, note]
        setStreamTools(streamToolsRef.current)
      }
      void persistLiveTranscriptRef.current()
    }
    // Cortar el turno y los deltas tardíos (la cancelación del backend llega
    // después que este clic — misma limpieza que abortActiveTurn).
    cancelPaintRef.current = true
    lastTurnRef.current = null
    expectedTurnRef.current = ''
    // R53: apagados el timer/raf del directo y del «Pensó» antes de vaciar el
    // buffer; el texto ya quedó cosechado arriba.
    cancelStreamFlush()
    cancelThinkPaint()
    streamBufRef.current.content = ''
    streamBufRef.current.reasoning = ''
    if (waiter) {
      turnWaitRef.current = null
      waiter.resolve('generación detenida')
    }
    // R52: el Stop conoce su chat y cancela ESA sesión; el espejo global solo
    // queda para la ventana sin sesión.
    {
      const sid = sessionIdRef.current || session?.id || ''
      const stop = sid
        ? bridge()?.CancelCoworkGenerationFor?.(sid)
        : bridge()?.CancelCoworkGeneration?.()
      void stop?.catch(() => undefined)
    }
    setLiveTokS(0)
    setStreamAssistant(null)
    setStatus('Detenido')
    setError('')
    setCanceledTurn({
      session_id: sessionIdRef.current || session?.id || undefined,
      workspace: workspaceRoot || undefined,
    })
  }

  const onComposerDragOver = (event: DragEvent<HTMLDivElement>) => {
    if (![...event.dataTransfer.types].includes('Files')) return
    event.preventDefault()
    event.dataTransfer.dropEffect = sending ? 'none' : 'copy'
    setDragOver(true)
  }

  const onComposerDragLeave = (event: DragEvent<HTMLDivElement>) => {
    const next = event.relatedTarget
    if (next instanceof Node && event.currentTarget.contains(next)) return
    setDragOver(false)
  }

  const onComposerDrop = (event: DragEvent<HTMLDivElement>) => {
    if (![...event.dataTransfer.types].includes('Files')) return
    event.preventDefault()
    setDragOver(false)
    const files = Array.from(event.dataTransfer.files || [])
    if (!files.length) return
    void ingestLocalFiles(files).catch((reason) => setError(formatUserError(reason)))
  }

  const threadItems = groupThreadMessages(messages)

  return (
    <div ref={workspaceRef} className={`new-workspace ${hasThread ? 'has-thread' : ''}`}>
      {!hasThread && (
        <div className="new-hero">
          <DitheredMark size={172} />
          <h1>{quote.title}</h1>
          <p>{quote.sub}</p>
        </div>
      )}

      {hasThread && (
        <SelectionContextHost className="new-thread" ref={threadRef}>
          {threadItems.map((item, index) => {
            if (item.kind === 'tools') {
              const currentTurn = !threadItems.slice(index + 1).some(
                (row) => row.kind === 'single' && row.message.role === 'user',
              )
              // R31: «sending» es global; «live» no puede encender el cronómetro
              // del bloque final de este chat si el turno que corre es de OTRO
              // chat (turnWaitRef guarda el dueño exacto del turno en espera).
              // Con turnWaitRef vacío (instantes de arranque/fin), se toma este
              // chat por suyo — nadie más puede tenerlo.
              const live = sending && currentTurn &&
                (turnWaitRef.current?.sessionId ?? session?.id ?? '') === (session?.id ?? '')
              return (
                <article key={item.messages[0]?.id || 'tools'} className="new-message activity">
                  <ToolActivityList
                    messages={item.messages as ActivityMessage[]}
                    live={live}
                    startedAt={item.startedAt}
                    wallStart={live ? turnClock.start : 0}
                    wallEnd={live ? turnClock.end : 0}
                    onOpenPath={(path) => {
                      void bridge()?.OpenAgentPath?.(path).catch((reason) => setError(formatUserError(reason)))
                    }}
                    onRejectPath={(path) => {
                      void bridge()?.UndoAgentFile?.(path).catch((reason) => setError(formatUserError(reason)))
                    }}
                  />
                </article>
              )
            }
            const message = item.message
            return (
              <article key={message.id} className={`new-message ${message.role}`}>
                <div className="msg-body">
                  <MessageBody
                    content={message.content}
                    role={message.role === 'assistant' ? 'assistant' : 'user'}
                    reasoning={threadHasTools ? undefined : (message.reasoning || undefined)}
                    reasoningActive={!threadHasTools && sending && message.id === streamAssistant?.id}
                  />
                </div>
                {message.role === 'user' && !sending && !editingMessage && (
                  <div className="msg-actions">
                    <button
                      type="button"
                      className="msg-edit"
                      title="Editar y reejecutar: la conversación rebobina hasta aquí"
                      onClick={() => beginEditMessage(message)}
                    >
                      <Pencil size={12} /> Editar
                    </button>
                  </div>
                )}
              </article>
            )
          })}
          {!sending && (() => {
            // Regenerar: solo si lo último del hilo es una respuesta del modelo.
            const rows = threadItems.filter((row) => row.kind === 'single')
            const last = rows.length ? (rows[rows.length - 1] as { message: Message }).message : null
            if (!session || !last || last.role !== 'assistant') return null
            return (
              <div className="msg-actions thread">
                <button
                  type="button"
                  className="msg-edit"
                  title="Reejecutar tu último mensaje y sustituir esta respuesta"
                  onClick={regenerateLast}
                >
                  <RotateCcw size={12} /> Regenerar
                </button>
              </div>
            )
          })()}
          {pendingPlan && session && pendingPlan.session_id === session.id && (
            <PlanApprovalCard
              plan={pendingPlan.plan}
              onApprove={onPlanApprove}
              onReject={onPlanReject}
            />
          )}
          {sending && !pendingPlan && !streamAssistant?.content?.trim() && streamTools.length === 0 && turnAsides.length === 0 && (
            <article className="new-message assistant">
              <div className="msg-body">
                <ThinkingDisclosure text={thinkingLiveText || 'El modelo está trabajando…'} active />
              </div>
            </article>
          )}
        </SelectionContextHost>
      )}

      <div className="new-composer-shell">
        {/* Pregunta estructurada del agente (ask_user): tarjeta inline sobre la
            caja de escritura, para que el usuario siga viendo el chat mientras
            responde, con opciones y una fila de respuesta libre. */}
        {pendingAsk && (
          <div className="ask-user-card" role="group" aria-label="El agente necesita una decisión">
            <h3>{pendingAsk.question}</h3>
            <div className="ask-user-options">
              {pendingAsk.options.map((opt) => (
                <button
                  key={opt.label}
                  type="button"
                  className="ask-user-option"
                  onClick={() => {
                    const ask = pendingAsk
                    const sessionID = ask.session_id
                    const answer = opt.label
                    setPendingAsk(null)
                    setAskFreeText('')
                    // Si el puente falla, el agente queda esperando una respuesta
                    // que nadie dio: avisamos y devolvemos la tarjeta.
                    void bridge()?.SendUserAnswerChecked?.(sessionID, answer).catch((reason) => {
                      setError(formatUserError(reason))
                      setPendingAsk((prev) => prev ?? ask)
                    })
                  }}
                >
                  <strong>{opt.label}</strong>
                  {opt.description && <small>{opt.description}</small>}
                </button>
              ))}
              {pendingAsk.options.length === 0 && (
                <button
                  type="button"
                  className="ask-user-option"
                  onClick={() => {
                    const ask = pendingAsk
                    const sessionID = ask.session_id
                    setPendingAsk(null)
                    setAskFreeText('')
                    void bridge()?.SendUserAnswerChecked?.(sessionID, 'Sí, continua del punto actual').catch((reason) => {
                      setError(formatUserError(reason))
                      setPendingAsk((prev) => prev ?? ask)
                    })
                  }}
                >
                  <strong>Sí, continua</strong>
                </button>
              )}
            </div>
            <form
              className="ask-user-free"
              onSubmit={(e) => {
                e.preventDefault()
                const answer = askFreeText.trim()
                if (!answer) return
                const ask = pendingAsk
                const sessionID = ask.session_id
                setPendingAsk(null)
                setAskFreeText('')
                void bridge()?.SendUserAnswerChecked?.(sessionID, answer).catch((reason) => {
                  setError(formatUserError(reason))
                  setPendingAsk((prev) => prev ?? ask)
                })
              }}
            >
              <input
                type="text"
                value={askFreeText}
                onChange={(e) => setAskFreeText(e.target.value)}
                placeholder="O escribe tu propia respuesta…"
                aria-label="Respuesta libre al agente"
              />
              <button type="submit" className="ask-user-send" disabled={!askFreeText.trim()}>
                Responder
              </button>
            </form>
          </div>
        )}
        {editingMessage && (
          <div className="edit-strip" role="status">
            <span>
              Editando un mensaje anterior: al enviar, la conversación rebobina hasta aquí y todo lo posterior se descarta.
            </span>
            <button type="button" onClick={cancelEditMessage}>Cancelar</button>
          </div>
        )}
        {canceledTurn && !sending && !interruptedTurn ? (
          <div className="interrupt-banner" role="status">
            <p>Se canceló el turno. El trabajo quedó incompleto.</p>
            <div>
              <button type="button" onClick={() => void resumeCanceledTurn()}>Continuar</button>
              <button type="button" className="ghost" onClick={() => {
                const sid = canceledTurn?.session_id || session?.id || ''
                setCanceledTurn(null)
                void bridge()?.DismissIncompleteCoworkTurn?.(sid)
                  .catch((reason) => { setError(formatUserError(reason)); setCanceledTurn({ session_id: sid, workspace: workspaceRoot || undefined }) })
              }}>Descartar</button>
            </div>
          </div>
        ) : null}
        {interruptedTurn && !sending ? (
          <div className="interrupt-banner" role="status">
            <p>
              La última tarea se cortó (apagón o cierre forzado).
              {interruptedTurn.target_file ? ` El archivo ${interruptedTurn.target_file.split(/[/\\]/).pop()} puede estar a medias.` : ' El archivo en disco puede estar a medias.'}
              {interruptedTurn.continue_marker ? ' Hay un marcador de continuación.' : ''}
            </p>
            <div>
              <button type="button" onClick={() => void resumeInterruptedTurn()}>Continuar</button>
              <button type="button" className="ghost" onClick={() => {
                const it = interruptedTurn
                const sid = it.session_id || session?.id || ''
                setInterruptedTurn(null)
                void bridge()?.DismissIncompleteCoworkTurn?.(sid)
                  .catch((reason) => { setError(formatUserError(reason)); setInterruptedTurn((prev) => prev ?? it) })
              }}>Descartar</button>
            </div>
          </div>
        ) : null}
        {hasThread && (
          <button
            type="button"
            className={`jump-bottom-btn ${showJumpDown ? 'show' : ''}`}
            onClick={() => scrollThreadToBottom(true)}
            aria-label="Ir al final del chat"
            aria-hidden={!showJumpDown}
            tabIndex={showJumpDown ? 0 : -1}
            data-tip="Ir al final"
          >
            <ArrowDown size={16} />
          </button>
        )}
        <div className="new-composer-strip">
          <div className="mode-pills" role="group" aria-label="Modo de conversación">
            <button
              type="button"
              className={sessionMode === 'chat' ? 'active' : ''}
              onClick={() => void applySessionMode('chat')}
            >
              Chat
            </button>
            <button
              type="button"
              className={sessionMode === 'agent' ? 'active' : ''}
              onClick={() => void applySessionMode('agent')}
              data-tip="Trabajar con herramientas en una carpeta"
            >
              Taller
            </button>
          </div>
          {sessionMode === 'agent' ? (
            <button
              type="button"
              className="new-composer-tab"
              onClick={() => void pickFolder()}
              data-tip={workspaceRoot || 'Elegir carpeta de trabajo'}
              aria-label={folderChipName ? `Carpeta ${folderChipName}` : 'Elegir carpeta de trabajo'}
            >
              <FolderOpen size={13} />
              <span>{folderChipName || 'Elegir carpeta'}</span>
              <ChevronDown size={12} />
            </button>
          ) : null}
        </div>
        <div
          className={`new-composer ${dragOver ? 'drag-over' : ''}`}
          onDragOver={onComposerDragOver}
          onDragLeave={onComposerDragLeave}
          onDrop={onComposerDrop}
        >
          {/* Spark SSH, en vertical y pegados al borde izquierdo de la caja de
              escritura: acceso a las conexiones sin soltar el chat. Sin el
              feature `spark` del asiento el riel no se muestra (P2.4). */}
          {canSpark && <ConnectionRail onOpenPage={(page) => onNavigate(page)} />}
          {attachments.some((item) => item.kind !== 'folder') && (
            <div className="new-attachments">
              {attachments.filter((item) => item.kind !== 'folder').map((item) => (
                <AttachmentChip
                  key={item.path}
                  item={item}
                  onRemove={() => setAttachments((prev) => prev.filter((entry) => entry.path !== item.path))}
                />
              ))}
            </div>
          )}
          <ComposerContextHost
            onPasteText={(text) => {
              const el = textareaRef.current
              const current = promptRef.current
              if (!el) {
                setPrompt(current + text)
                return
              }
              const start = el.selectionStart ?? current.length
              const end = el.selectionEnd ?? current.length
              const next = current.slice(0, start) + text + current.slice(end)
              setPrompt(next)
              requestAnimationFrame(() => {
                el.focus()
                const pues = start + text.length
                el.setSelectionRange(pues, pues)
              })
            }}
            onPasteCapture={(event) => {
              const items = Array.from(event.clipboardData?.items || [])
              const images = items.filter((item) => item.type.startsWith('image/'))
              if (!images.length) return
              event.preventDefault()
              for (const item of images) {
                const file = item.getAsFile()
                if (file) void attachPastedImage(file).catch((reason) => setError(formatUserError(reason)))
              }
            }}
          >
            <textarea
              ref={textareaRef}
              rows={hasThread ? 2 : 3}
              value={prompt}
              onChange={(event) => setPrompt(event.target.value)}
              placeholder={composerPlaceholder}
              onKeyDown={(event) => {
                if (event.key === 'Enter' && !event.shiftKey) {
                  event.preventDefault()
                  void runSubmit()
                }
              }}
            />
          </ComposerContextHost>
          {slashMatches.length > 0 && (
            <div className="slash-suggestions" role="listbox" aria-label="Comandos disponibles">
              {slashMatches.map((cmd) => (
                <button key={cmd.name} type="button" role="option" onClick={() => setPrompt(`/${cmd.name} `)}>
                  <code>/{cmd.name}</code>
                  <span>{cmd.description}</span>
                </button>
              ))}
            </div>
          )}
          <div className="new-composer-bar">
            <div className="new-composer-left">
              {listening ? (
                voiceStage === 'recording' ? (
                  <div className="wave" data-tip="Grabando… pulsa el micrófono o «Enviar» al terminar">
                    <i /><i /><i /><i /><i /><i /><i />
                  </div>
                ) : (
                  // Preparando el modelo o transcribiendo: onda lenta + texto.
                  <div className="wave voice-busy" data-tip={voiceStage === 'preparing'
                    ? (voiceProgress >= 0 ? `Preparando Whisper local… ${voiceProgress}%` : 'Preparando Whisper local…')
                    : 'Transcribiendo con Whisper local…'}>
                    <i /><i /><i /><i /><i /><i /><i />
                    <span className="voice-busy-label">
                      {voiceStage === 'preparing'
                        ? (voiceProgress >= 0 ? `Preparando Whisper… ${voiceProgress}%` : 'Preparando Whisper…')
                        : 'Transcribiendo…'}
                    </span>
                  </div>
                )
              ) : (
                <>
                <div className="attach-wrap" ref={attachWrapRef}>
                <button
                  type="button"
                  className={`composer-icon ${attachOpen ? 'open' : ''}`}
                  aria-label="Adjuntar"
                  aria-expanded={attachOpen}
                  onClick={() => setAttachOpen((value) => !value)}
                >
                  {attachOpen ? <X size={18} /> : <Plus size={18} />}
                </button>
                <div className={`attach-menu ${attachOpen ? 'open' : ''}`} ref={attachMenuRef}>
                  <button type="button" onClick={() => void pickFolder()}><FolderOpen size={15} /> Carpeta de trabajo</button>
                  <button type="button" onClick={() => void pickFiles()}><Upload size={15} /> Subir archivos</button>
                  <button type="button" onClick={() => { setAttachOpen(false); fileInputRef.current?.click() }}><Paperclip size={15} /> Desde este equipo</button>
                  {sessionMode === 'agent' && (
                    <>
                      <div className="attach-menu-sep" />
                      {(['ask', 'project', 'autonomous'] as PermissionMode[]).map((mode) => {
                        const Icon = permissionIcons[mode]
                        return (
                          <button
                            key={mode}
                            type="button"
                            className={permission === mode ? 'active' : ''}
                            onClick={() => { setAttachOpen(false); void applyPermission(mode) }}
                          >
                            <Icon size={15} /> {permissionLabels[mode]}
                          </button>
                        )
                      })}
                    </>
                  )}
                  {session?.id ? (
                    <button type="button" onClick={() => { setAttachOpen(false); void toggleShareToGroup() }}>
                      <Users size={15} /> {session.shared ? 'Quitar del grupo' : 'Añadir al grupo'}
                    </button>
                  ) : null}
                </div>
              </div>
              <button
                type="button"
                className={`composer-icon think-chip ${reasoningEnabled ? 'on' : ''}`}
                aria-label={reasoningEnabled ? 'Pensamiento encendido' : 'Pensamiento apagado'}
                aria-pressed={reasoningEnabled}
                data-tip={reasoningEnabled
                  ? 'Pensamiento: el modelo delibera antes de responder'
                  : 'Pensamiento apagado: respuesta directa'}
                onClick={toggleReasoning}
              >
                <Brain size={17} strokeWidth={1.75} />
              </button>
              <button
                type="button"
                className={`composer-icon think-chip ${webEnabled ? 'on' : ''}`}
                aria-label={webEnabled ? 'Buscar en internet encendido' : 'Buscar en internet apagado'}
                aria-pressed={webEnabled}
                data-tip={webEnabled
                  ? 'Buscar en internet: la IA consulta la web para responder cosas frescas (tiempo, noticias…)'
                  : 'Buscar en internet apagado: responde solo con lo que ya sabe'}
                onClick={toggleWebSearch}
              >
                <Globe size={17} strokeWidth={1.75} />
              </button>
              <button
                type="button"
                className={`composer-icon goal-chip edits-chip ${editsEnabled ? 'on' : ''}`}
                aria-label={editsEnabled ? 'Modificación encendida' : 'Modificación apagada'}
                aria-pressed={editsEnabled}
                data-tip={editsEnabled
                  ? 'Modificación: la IA puede editar, crear, borrar y mover archivos, y ejecutar comandos'
                  : 'Modificación apagada: la IA solo puede leer — nada de editar, borrar, mover ni ejecutar'}
                onClick={toggleEdits}
              >
                {editsEnabled ? <Pencil size={17} strokeWidth={1.75} /> : <PencilOff size={17} strokeWidth={1.75} />}
              </button>
              {sessionMode === 'agent' ? (
                <button
                  type="button"
                  className={`composer-icon goal-chip ${planMode ? 'on' : ''}`}
                  aria-label={planMode ? 'Modo plan encendido' : 'Modo plan apagado'}
                  aria-pressed={planMode}
                  data-tip={planMode
                    ? 'Encendido: el agente propone un plan y espera tu aprobación antes de tocar archivos.'
                    : 'Apagado: el agente puede editar directamente.'}
                  onClick={() => void togglePlanMode()}
                >
                  <ListChecks size={17} strokeWidth={1.75} />
                </button>
              ) : null}
              <button
                type="button"
                className={`composer-icon goal-chip ${computerOn ? 'on' : ''}`}
                aria-label={computerOn ? 'Control del ordenador encendido' : 'Control del ordenador apagado'}
                aria-pressed={computerOn}
                data-tip={computerOn
                  ? 'Control del ordenador: la IA ve la pantalla y maneja ratón y teclado sin preguntar en cada acción.'
                  : 'Control del ordenador apagado: la IA no puede ver ni tocar el escritorio.'}
                onClick={() => {
                  const next = !computerOn
                  setComputerOn(next)
                  void bridge()?.SetComputerUseEnabled?.(next).catch(() => setComputerOn(!next))
                }}
              >
                <MousePointer2 size={17} strokeWidth={1.75} />
              </button>
              {(workshopHost || sessionRemote || remotePending) ? (
                <button
                  type="button"
                  className={`composer-icon ssh-workshop-chip ${sessionRemote ? 'on' : ''} ${remotePending && !sessionRemote ? 'pending' : ''}`}
                  aria-label={sessionRemote
                    ? `Taller remoto en ${workshopHost?.name || 'el equipo'} — apagar`
                    : remotePending
                      ? 'Taller remoto en espera: se activa al enviar el primer mensaje — clic para cancelar'
                      : `Trabajar en ${workshopHost?.name || 'el equipo'} por SSH`}
                  aria-pressed={Boolean(sessionRemote)}
                  data-tip={sessionRemote
                    ? `Taller remoto: ${workshopHost?.name || ''} · ${sessionRemote.dir} — clic para volver a este PC`
                    : remotePending
                      ? 'Taller remoto en espera: se activa al enviar el primer mensaje'
                      : `Taller remoto: trabajar en «${workshopHost?.name || ''}» por SSH — clic para empezar`}
                  onClick={toggleRemoteWorkshop}
                >
                  <Server size={17} strokeWidth={1.75} />
                  <span className="ssh-chip-name">
                    {remotePending && !sessionRemote ? 'en espera' : workshopHost?.name || 'remoto'}
                  </span>
                </button>
              ) : null}
                </>
              )}
            </div>
            <div className="new-composer-right">
              {showTokS && displayTokS > 0 ? (
                <span
                  className="toks-chip"
                  data-tip={liveTokEstimated ? 'Velocidad estimada (modo administrador)' : 'Velocidad de generación'}
                  aria-label={`${displayTokS.toFixed(1)} tokens por segundo`}
                >
                  {`${displayTokS.toFixed(1)} tok/s${liveTokEstimated ? ' est.' : ''}`}
                </span>
              ) : null}
              <div className="model-wrap" ref={modelWrapRef}>
                <button
                  type="button"
                  className={`context-chip ${contextPct >= 85 ? 'warn' : ''} ${contextPct >= 95 ? 'full' : ''} ${contextOpen ? 'open' : ''}`}
                  data-tip={`Memoria de la conversación: vas usando el ${contextPct}%. Click para ver el desglose.`}
                  aria-label={`Memoria de la conversación ${contextPct}%`}
                  aria-expanded={contextOpen}
                  onClick={() => {
                    setModelsOpen(false)
                    setHubSettings(false)
                    setContextOpen((value) => !value)
                  }}
                >
                  <ContextInfinity pct={contextPct} />
                </button>
                <button
                  type="button"
                  className={`model-chip ${modelsOpen && !hubSettings ? 'open' : ''} ${hubBusy ? 'loading' : ''} ${motorReady ? 'ready' : ''}`}
                  onClick={() => {
                    if (hubBusy) return
                    if (modelsOpen && !hubSettings) {
                      setModelsOpen(false)
                      setHubSettings(false)
                      return
                    }
                    setContextOpen(false)
                    setHubSettings(false)
                    setModelsOpen(true)
                  }}
                  data-tip={hubBusy ? (loadProgress?.message || 'Cargando modelo') : (motorReady ? modelLabel : (activeModel ? `${modelLabel} (seleccionado)` : 'Seleccionar modelo'))}
                >
                  <span>{chipLabel}</span>
                  {!motorReady && activeModel && !hubBusy && <span className="model-chip-dot" data-tip="Seleccionado, no cargado" />}
                  <ChevronDown size={13} />
                </button>
                {contextOpen && (
                  <ContextPopover
                    messages={messages}
                    prompt={prompt}
                    contextWindow={contextWindow}
                    ignoreRef={modelWrapRef}
                    onManage={() => {
                      setContextOpen(false)
                      setHubSettings(true)
                      setModelsOpen(true)
                    }}
                    onClose={() => setContextOpen(false)}
                  />
                )}
                {(modelsOpen || hubBusy) && (hubBusy || hubSettings ? (
                  <ModelHubPanel
                    localAI={localAI}
                    busy={hubBusy}
                    loadProgress={loadProgress}
                    modelsDir={modelsDir}
                    openSettings={hubSettings}
                    ignoreRef={modelWrapRef}
                    onClose={() => { if (!hubBusy) { setModelsOpen(false); setHubSettings(false) } }}
                    onState={setLocalAI}
                    onError={(message) => setError(formatUserError(message))}
                    onBusy={setHubBusy}
                    onModelsDir={setModelsDir}
                    onOpenControl={() => onNavigate('control')}
                  />
                ) : (
                  <ModelQuickPicker
                    localAI={localAI}
                    busy={hubBusy}
                    ignoreRef={modelWrapRef}
                    onState={setLocalAI}
                    onBusy={setHubBusy}
                    onError={(message) => setError(formatUserError(message))}
                    onManage={() => setHubSettings(true)}
                    onClose={() => setModelsOpen(false)}
                  />
                ))}
              </div>
              <button type="button" className={`composer-icon ${listening ? 'on' : ''}`} aria-label="Voz" onClick={toggleVoice}>
                {listening ? <MicOff size={17} /> : <Mic size={17} />}
              </button>
              {listening ? (
                <>
                  <button
                    type="button"
                    className="send-chip stop"
                    aria-label="Cancelar dictado"
                    data-tip="Cancelar dictado"
                    disabled={voiceStage === 'transcribing'}
                    onClick={() => stopVoice()}
                  >
                    <X size={14} />
                  </button>
                  <button
                    type="button"
                    className="send-chip"
                    aria-label="Enviar dictado"
                    data-tip={voiceStage === 'transcribing' ? 'Transcribiendo…' : 'Enviar dictado'}
                    disabled={voiceStage === 'transcribing'}
                    onClick={() => stopVoice({ send: true })}
                  >
                    <ArrowUp size={18} />
                  </button>
                </>
              ) : sending ? (
                // R32: con un turno ajeno en vuelo, Detener no hace nada en este
                // chat; la guarda de stopGeneration lo dice, pero el botón
                // también se apaga para no prometer lo que no puede cumplir.
                <button
                  type="button"
                  className="send-chip stop"
                  onClick={stopGeneration}
                  disabled={Boolean(turnWaitRef.current && turnWaitRef.current.sessionId !== (sessionIdRef.current || session?.id || ''))}
                  aria-label="Detener"
                  data-tip={Boolean(turnWaitRef.current && turnWaitRef.current.sessionId !== (sessionIdRef.current || session?.id || ''))
                    ? 'El turno en curso es de otro chat'
                    : 'Detener generación'}
                >
                  <Square size={14} fill="currentColor" />
                </button>
              ) : (
                <button
                  type="button"
                  className="send-chip"
                  disabled={!canSend && !(pendingPlan && session && pendingPlan.session_id === session.id)}
                  onClick={() => {
                    if (canSend) { void runSubmit(); return }
                    if (pendingPlan && session && pendingPlan.session_id === session.id && onPlanApprove) { onPlanApprove(); return }
                    textareaRef.current?.focus()
                  }}
                  aria-label="Enviar"
                  data-tip={pendingPlan && session && pendingPlan.session_id === session.id
                    ? 'Aprobar el plan propuesto'
                    : 'Enviar'}
                >
                  <ArrowUp size={18} />
                </button>
              )}
            </div>
          </div>
        </div>
        {(status || error || (hubBusy && loadProgress)) && (
          <p className={`new-status ${error ? 'error' : ''}`}>
            {error || status || loadProgress?.message}
          </p>
        )}
        {hubBusy && (
          <div className="new-load-bar" aria-hidden>
            <i style={{ width: `${Math.max(4, Math.min(100, loadProgress?.percent ?? 8))}%` }} />
          </div>
        )}
      </div>

      <input
        ref={fileInputRef}
        type="file"
        multiple
        hidden
        onChange={(event) => {
          const files = Array.from(event.target.files || [])
          void ingestLocalFiles(files).catch((reason) => setError(formatUserError(reason)))
          event.target.value = ''
        }}
      />

      {freshChatConfirm && (
        <div className="native-modal-backdrop" onMouseDown={(event) => event.target === event.currentTarget && setFreshChatConfirm(false)}>
          <div className="confirm-dialog">
            <h3>Hay una tarea en curso</h3>
            <p>Crear un chat nuevo detendrá la generación actual.</p>
            <div>
              <button type="button" onClick={() => setFreshChatConfirm(false)}>Cancelar</button>
              <button type="button" className="danger" onClick={() => void startFreshChat(true)}>Detener y crear</button>
            </div>
          </div>
        </div>
      )}

      {pendingTool && (
        <ToolApprovalModal
          request={pendingTool}
          onAllow={() => {
            const id = pendingTool.id
            setPendingTool(null)
            // Sin catch, la promesa rechazada dejaría al agente esperando la
            // resolución que el usuario cree haber dado (bug invisible).
            void bridge()?.ResolveAgentToolApproval?.(id, true).catch((reason) => {
              setError(formatUserError(reason))
            })
          }}
          onAllowTurn={() => {
            setPendingTool(null)
            // R75: el id viaja con la tarjeta — es la del chat que el usuario
            // ve. Sin id, con dos tarjetas pendientes, el backend no adivina.
            void bridge()?.AllowAgentToolsForTurnFor?.(session?.id || '').catch((reason) => {
              setError(formatUserError(reason))
            })
          }}
          onAllowAlways={() => {
            const id = pendingTool.id
            setPendingTool(null)
            void bridge()?.AlwaysAllowAgentTool?.(id).catch((reason) => {
              setError(formatUserError(reason))
            })
          }}
          onDeny={() => {
            const id = pendingTool.id
            setPendingTool(null)
            void bridge()?.ResolveAgentToolApproval?.(id, false).catch((reason) => {
              setError(formatUserError(reason))
            })
          }}
        />
      )}

      {/* Espejo en vivo: lo que el agente está viendo del escritorio. */}
      <AgentLiveView
        captures={liveCaptures}
        open={liveViewOpen}
        onClose={() => setLiveViewOpen(false)}
      />

      {/* Puerta de activación para clientes: clave única contra Estarus Control. */}
      {controlConfigured === false && !gateSkipped && (
        <ActivationGate
          onActivated={() => setControlConfigured(true)}
          onAdvanced={() => {
            localStorage.setItem('estarus.gate.skip', '1')
            setGateSkipped(true)
          }}
        />
      )}

      {/* El plan actual y el trabajo del agente se muestran en el panel derecho
          «Plan Actual:» de la interfaz general (App), no como strip superpuesto
          abajo a la izquierda. */}
    </div>
  )
}
