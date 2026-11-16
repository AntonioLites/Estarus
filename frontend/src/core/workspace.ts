import { appBridge } from './bridge'

/** Tipos y llamadas del explorador de carpetas y del panel de cambios. */

export type WorkspaceEntryInfo = {
  name: string
  path: string
  ext: string
  is_dir: boolean
  size: number
  modified_at: string
  missing: boolean
  has_children: boolean
}

export type WorkspaceRootInfo = {
  label: string
  path: string
  kind: string
  exists: boolean
}

export type WorkspaceListingInfo = {
  path: string
  parent: string
  exists: boolean
  truncated: boolean
  dirs: number
  files: number
  entries: WorkspaceEntryInfo[]
  roots: WorkspaceRootInfo[]
  message: string
}

export type WorkspaceChangeFileInfo = {
  path: string
  status: string
  label: string
  added: number
  deleted: number
  staged: boolean
  untracked: boolean
  diff: string
  truncated: boolean
}

export type AgentChangeInfo = {
  id: string
  turn_id: string
  tool: string
  kind: string
  path: string
  new_path?: string
  created: boolean
  diff?: string
  created_at: string
  undone: boolean
}

export type WorkspaceChangesInfo = {
  dir: string
  branch: string
  is_repo: boolean
  files: WorkspaceChangeFileInfo[]
  session_changes: AgentChangeInfo[]
  added_total: number
  deleted_total: number
  message: string
  checked_at: string
}

type WorkspaceBridge = {
  ListWorkspaceRoots?: () => Promise<WorkspaceRootInfo[]>
  ListWorkspaceDir?: (path: string) => Promise<WorkspaceListingInfo>
  GetWorkspaceChanges?: (workingDir: string) => Promise<WorkspaceChangesInfo>
  GetAgentWorkspaceRoot?: () => Promise<string>
  OpenAgentPath?: (path: string) => Promise<void>
}

export function workspaceBridge(): WorkspaceBridge {
  return appBridge<WorkspaceBridge>() ?? {}
}

export async function listWorkspaceDir(path: string): Promise<WorkspaceListingInfo | null> {
  try {
    return (await workspaceBridge().ListWorkspaceDir?.(path ?? '')) ?? null
  } catch {
    return null
  }
}

export async function getWorkspaceChanges(workingDir = ''): Promise<WorkspaceChangesInfo | null> {
  try {
    return (await workspaceBridge().GetWorkspaceChanges?.(workingDir)) ?? null
  } catch {
    return null
  }
}

export function openInOS(path: string): void {
  void workspaceBridge().OpenAgentPath?.(path).catch(() => undefined)
}

/**
 * Lo que estaba mirando cada chat: su carpeta y el archivo abierto. Así, al
 * volver a un chat, el explorador enseña exactamente lo suyo. Se guarda en el
 * navegador (localStorage), mapeado por id de chat y con tope para no crecer sin fin.
 */
const VIEW_KEY = 'estarus_ws_vista_por_chat'
const VIEW_MAX = 200

export type ChatViewState = { folder: string; file: string }

/** El mapa guardado; vacío si no había nada o si lo que había no era válido. */
function readViewMap(): Record<string, ChatViewState> {
  try {
    const raw = localStorage.getItem(VIEW_KEY)
    if (!raw) return {}
    const map = JSON.parse(raw) as Record<string, ChatViewState>
    return map && typeof map === 'object' ? map : {}
  } catch {
    return {}
  }
}

export function readChatViewState(sessionKey: string): ChatViewState | null {
  const view = readViewMap()[sessionKey]
  return view && typeof view.folder === 'string' ? { folder: view.folder, file: view.file ?? '' } : null
}

export function saveChatViewState(sessionKey: string, view: ChatViewState): void {
  try {
    const map = readViewMap()
    map[sessionKey] = { folder: view.folder ?? '', file: view.file ?? '' }
    const keys = Object.keys(map)
    for (const key of keys.slice(0, Math.max(0, keys.length - VIEW_MAX))) delete map[key]
    localStorage.setItem(VIEW_KEY, JSON.stringify(map))
  } catch {
    // sin sitio o bloqueado: el explorador sigue funcionando, solo no recuerda
  }
}

/** Al borrar un chat desaparece también su recuerdo. */
export function forgetChatViewState(sessionKey: string): void {
  try {
    const raw = localStorage.getItem(VIEW_KEY)
    if (!raw) return
    const map = JSON.parse(raw) as Record<string, ChatViewState>
    if (!(sessionKey in map)) return
    delete map[sessionKey]
    localStorage.setItem(VIEW_KEY, JSON.stringify(map))
  } catch {
    // ignorado
  }
}

/** «4,1 MB» / «812 KB» / «1,2 KB». */
export function formatBytes(size: number): string {
  if (!Number.isFinite(size) || size < 0) return ''
  if (size < 1024) return `${size} B`
  const kb = size / 1024
  if (kb < 1024) return `${kb < 10 ? kb.toFixed(1).replace('.', ',') : Math.round(kb)} KB`
  const mb = kb / 1024
  if (mb < 1024) return `${mb < 10 ? mb.toFixed(1).replace('.', ',') : Math.round(mb)} MB`
  return `${(mb / 1024).toFixed(1).replace('.', ',')} GB`
}

/** Cuándo modificó: «hace 5 min», «ayer», «12 mar». */
export function formatWhen(value: string): string {
  if (!value) return ''
  const stamp = Date.parse(value)
  if (Number.isNaN(stamp)) return ''
  const date = new Date(stamp)
  const now = new Date()
  const minutes = Math.round((now.getTime() - stamp) / 60000)
  if (minutes < 1) return 'ahora'
  if (minutes < 60) return `hace ${minutes} min`
  const hours = Math.round(minutes / 60)
  if (hours < 24 && date.getDate() === now.getDate()) return `hace ${hours} h`
  const yesterday = new Date(now.getTime() - 86400000)
  if (date.getDate() === yesterday.getDate() && date.getMonth() === yesterday.getMonth()) return 'ayer'
  const sameYear = date.getFullYear() === now.getFullYear()
  const month = date.toLocaleDateString('es-ES', { month: 'short' }).replace('.', '')
  return sameYear ? `${date.getDate()} ${month}` : `${date.getDate()} ${month} ${date.getFullYear()}`
}

/** Nombre de un archivo/carpetA para el árbol (sin ruta). */
export function baseName(path: string): string {
  const clean = (path || '').replace(/[\\/]+$/, '')
  const parts = clean.split(/[\\/]/)
  return parts[parts.length - 1] || clean
}

export type DiffLine = { kind: 'add' | 'del' | 'hunk' | 'meta' | 'ctx'; text: string }

/** Convierte un diff unificado en líneas pintables. */
export function parseDiffLines(diff: string): DiffLine[] {
  const out: DiffLine[] = []
  for (const raw of (diff || '').replace(/\r/g, '').split('\n')) {
    if (raw.startsWith('+++ ') || raw.startsWith('--- ')) out.push({ kind: 'meta', text: raw })
    else if (raw.startsWith('@@')) out.push({ kind: 'hunk', text: raw })
    else if (raw.startsWith('+')) out.push({ kind: 'add', text: raw.slice(1) })
    else if (raw.startsWith('-')) out.push({ kind: 'del', text: raw.slice(1) })
    else out.push({ kind: 'ctx', text: raw.startsWith(' ') ? raw.slice(1) : raw })
  }
  return out
}

/** Colores por estado de git para el panel de cambios. */
export function changeStatusColor(status: string): string {
  switch (status) {
    case 'A':
    case '?':
      return 'var(--mint)'
    case 'D':
      return 'var(--coral)'
    case 'R':
      return 'var(--tool-usage)'
    case 'U':
      return 'var(--amber)'
    default:
      return 'var(--amber)'
  }
}
