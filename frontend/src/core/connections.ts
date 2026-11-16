import { appBridge } from './bridge'

/**
 * Tipos y llamadas compartidas por los dos conectores del lateral:
 * el Spark por SSH (a través de Tailscale) y GitHub. Las vistas y los botones
 * del sidebar leen de aquí para no duplicar shape ni puente.
 */

export type RemoteHostInfo = {
  id: string
  name: string
  host: string
  port: number
  user: string
  key_path: string
  key_exists: boolean
  source: string
  connected: boolean
  reachable: boolean
  latency_ms: number
  last_error: string
  last_checked_at: string
  remote_hostname: string
  remote_os: string
  remote_home: string
  uptime_seconds: number
  /** Si el usuario dejó que la IA trabaje en este equipo. */
  ai_access: boolean
}

export type TailscalePeerInfo = {
  name: string
  ip: string
  os: string
  online: boolean
  direct: boolean
}

export type TailscaleInfo = {
  installed: boolean
  running: boolean
  self_name: string
  self_ip: string
  peers: TailscalePeerInfo[]
  message: string
}

export type RemoteStateInfo = {
  hosts: RemoteHostInfo[]
  tailscale: TailscaleInfo
  ssh_client: string
  ssh_config_path: string
  known_hosts_path: string
  connected_count: number
  message: string
}

export type RemoteCommandOutcome = {
  host_id: string
  command: string
  stdout: string
  stderr: string
  exit_code: number
  duration_ms: number
  ok: boolean
  error: string
}

/** Entrada de una carpeta remota (shape familiar al explorador local). */
export type RemoteEntryInfo = {
  name: string
  path: string
  is_dir: boolean
  size: number
  modified_at: string
}

/** Contenido de una carpeta del equipo remoto, para el panel «Archivos». */
export type RemoteListingInfo = {
  host_id: string
  path: string
  parent: string
  exists: boolean
  truncated: boolean
  dirs: number
  files: number
  entries: RemoteEntryInfo[]
  error: string
}

/** «git status» de una carpeta remota, para la pestaña «Cambios». */
export type RemoteGitStatusInfo = {
  host_id: string
  path: string
  is_repo: boolean
  branch: string
  entries: string[]
  clean: boolean
  error: string
}

export type GitHubStatusInfo = {
  connected: boolean
  login: string
  name: string
  message: string
  avatar_url: string
  token_source: string
  source_label: string
  token_hint: string
}

export type GitHubRepoInfo = {
  name: string
  full_name: string
  clone_url: string
  private: boolean
}

/** Una cuenta de GitHub guardada (la clave jamás llega aquí: solo la pista). */
export type GitHubAccountInfo = {
  id: string
  login: string
  name: string
  avatar_url: string
  token_source: string
  source_label: string
  token_hint: string
  active: boolean
  created_at: string
}

/** La lista de cuentas, cuál está en uso y si la IA puede trabajar en GitHub. */
export type GitHubAccountsInfo = {
  accounts: GitHubAccountInfo[]
  active_id: string
  ai_access: boolean
  active_login: string
  count: number
  message: string
}

export type GitProjectInfo = {
  id: string
  name: string
  working_dir?: string
  repo_url?: string
}

/** Estado de la conexión con Estarus Control (GetCentralitaState, sin secretos). */
export type ControlConnectionInfo = {
  configured: boolean
  base_url: string
  has_api_key: boolean
  healthy: boolean
  message: string
}

type ConnectionBridge = {
  GetRemoteState?: () => Promise<RemoteStateInfo>
  ConnectRemote?: (hostID: string) => Promise<RemoteStateInfo>
  DisconnectRemote?: (hostID: string) => Promise<RemoteStateInfo>
  ProbeRemoteHost?: (hostID: string) => Promise<RemoteStateInfo>
  RunRemoteCommand?: (hostID: string, command: string) => Promise<RemoteCommandOutcome>
  AddRemoteHost?: (name: string, host: string, user: string, port: number, keyPath: string) => Promise<RemoteStateInfo>
  RemoveRemoteHost?: (hostID: string) => Promise<RemoteStateInfo>
  /** TOFU: primer contacto con un servidor SSH — confirmar su huella o no. */
  ResolveRemoteHostKey?: (id: string, trust: boolean) => Promise<void>
  /** Dejar que la IA use (o no) un equipo concreto. */
  SetRemoteAIAccess?: (hostID: string, enabled: boolean) => Promise<RemoteStateInfo>
  /** Taller remoto: fijar/quitar la carpeta de un chat en el equipo. */
  SetSessionRemoteTarget?: (sessionID: string, hostID: string, remotePath: string) => Promise<unknown>
  ClearSessionRemoteTarget?: (sessionID: string) => Promise<unknown>
  /** Carpeta remota para el panel «Archivos» y git para «Cambios». */
  ListRemoteDir?: (hostID: string, dir: string) => Promise<RemoteListingInfo>
  GetRemoteGitStatus?: (hostID: string, dir: string) => Promise<RemoteGitStatusInfo>
  GetGitHubStatus?: () => Promise<GitHubStatusInfo>
  /** Conexión con Estarus Control (URL/clave/estado, sin secretos). */
  GetCentralitaState?: () => Promise<ControlConnectionInfo>
  /** Cuentas de GitHub: ver todas, añadir, cambiar de activa, quitar. */
  ListGitHubAccounts?: () => Promise<GitHubAccountsInfo>
  AddGitHubAccount?: (token: string) => Promise<GitHubAccountsInfo>
  UseGitHubAccount?: (accountID: string) => Promise<GitHubStatusInfo>
  RemoveGitHubAccount?: (accountID: string) => Promise<GitHubAccountsInfo>
  /** Dejar que la IA trabaje en GitHub con la cuenta activa. */
  SetGitHubAIAccess?: (enabled: boolean) => Promise<GitHubAccountsInfo>
  ConnectGitHub?: () => Promise<GitHubStatusInfo>
  DisconnectGitHub?: () => Promise<GitHubStatusInfo>
  SetGitHubToken?: (token: string) => Promise<GitHubStatusInfo>
  ClearGitHubToken?: () => Promise<GitHubStatusInfo>
  OpenGitHubTokenPage?: () => Promise<void>
  ListGitHubRepos?: () => Promise<GitHubRepoInfo[]>
  GetProjects?: () => Promise<GitProjectInfo[]>
  GitProjectPull?: (projectID: string) => Promise<string>
  GitProjectPush?: (projectID: string, message: string) => Promise<string>
  ImportGitHubProject?: (repoURL: string, targetDir: string) => Promise<GitProjectInfo>
  OpenAgentPath?: (path: string) => Promise<void>
}

export function connectionBridge(): ConnectionBridge {
  return appBridge<ConnectionBridge>() ?? {}
}

/** Parte el ssh_target de una sesión («hostID::/ruta»). Null = chat local. */
export function parseRemoteTarget(target?: string | null): { hostID: string; dir: string } | null {
  if (!target) return null
  const sep = target.indexOf('::')
  if (sep <= 0) return null
  const hostID = target.slice(0, sep).trim()
  const dir = target.slice(sep + 2).trim()
  if (!hostID) return null
  return { hostID, dir }
}

/** Mensaje legible de un fallo del puente (Wails rechaza con string o Error). */
export function connectionError(err: unknown, fallback: string): string {
  if (err instanceof Error && err.message.trim()) return err.message.trim()
  if (typeof err === 'string' && err.trim()) return err.trim()
  return fallback
}

export async function fetchRemoteState(): Promise<RemoteStateInfo | null> {
  try {
    return (await connectionBridge().GetRemoteState?.()) ?? null
  } catch {
    return null
  }
}

export async function fetchGitHubStatus(): Promise<GitHubStatusInfo | null> {
  try {
    return (await connectionBridge().GetGitHubStatus?.()) ?? null
  } catch {
    return null
  }
}

/** Estado de la conexión con Estarus Control (null si el puente aún no responde). */
export async function fetchControlStatus(): Promise<ControlConnectionInfo | null> {
  try {
    return (await connectionBridge().GetCentralitaState?.()) ?? null
  } catch {
    return null
  }
}

/** Todas las cuentas de GitHub guardadas (vacío si el puente aún no las tiene). */
export async function fetchGitHubAccounts(): Promise<GitHubAccountsInfo | null> {
  try {
    return (await connectionBridge().ListGitHubAccounts?.()) ?? null
  } catch {
    return null
  }
}

/** «3h 12m» a partir de segundos de uptime. */
export function formatUptime(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return '—'
  const days = Math.floor(seconds / 86400)
  const hours = Math.floor((seconds % 86400) / 3600)
  const minutes = Math.floor((seconds % 3600) / 60)
  if (days > 0) return `${days}d ${hours}h`
  if (hours > 0) return `${hours}h ${minutes}m`
  return `${minutes}m`
}

/** Nombre corto del sistema operativo remoto: «Linux aarch64». */
export function shortRemoteOS(value: string): string {
  const parts = value.trim().split(/\s+/)
  if (parts.length < 2) return value.trim() || '—'
  const kernel = parts[0] === 'Linux' ? 'Linux' : parts[0]
  const arch = parts[parts.length - 1]
  return `${kernel} ${arch}`
}

/**
 * Aviso entre vistas y botones del lateral: tras conectar/desconectar, los
 * indicadores del sidebar se refrescan al momento sin esperar al poll.
 */
const CONNECTIONS_EVENT = 'estarus:connections-changed'

export function notifyConnectionsChanged(): void {
  window.dispatchEvent(new Event(CONNECTIONS_EVENT))
}

export function onConnectionsChanged(handler: () => void): () => void {
  window.addEventListener(CONNECTIONS_EVENT, handler)
  return () => window.removeEventListener(CONNECTIONS_EVENT, handler)
}

/* --- Estado compartido ----------------------------------------------------
   UN solo sondeo para todos los indicadores (barra lateral, pastilla Glance y
   riel del chat). GetRemoteState consulta Tailscale y lee ~/.ssh/config, así
   que duplicarlo por cada botón salía caro. */
export type ConnectionSnapshot = {
  remote: RemoteStateInfo | null
  github: GitHubStatusInfo | null
  control: ControlConnectionInfo | null
}

const POLL_MS = 30_000
let snapshot: ConnectionSnapshot = { remote: null, github: null, control: null }
let pollTimer = 0
let polling = false
const watchers = new Set<(next: ConnectionSnapshot) => void>()

async function pollConnections(): Promise<void> {
  if (polling) return
  polling = true
  try {
    const [remote, github, control] = await Promise.all([fetchRemoteState(), fetchGitHubStatus(), fetchControlStatus()])
    snapshot = { remote, github, control }
    watchers.forEach((emit) => emit(snapshot))
  } finally {
    polling = false
  }
}

export function connectionSnapshot(): ConnectionSnapshot {
  return snapshot
}

/** Se suscribe al estado compartido y enciende/apaga el sondeo según haga falta. */
export function subscribeConnections(emit: (next: ConnectionSnapshot) => void): () => void {
  watchers.add(emit)
  emit(snapshot)
  if (!pollTimer) {
    void pollConnections()
    pollTimer = window.setInterval(() => {
      void pollConnections()
    }, POLL_MS)
  }
  const offEvent = onConnectionsChanged(() => {
    void pollConnections()
  })
  return () => {
    watchers.delete(emit)
    offEvent()
    if (!watchers.size && pollTimer) {
      window.clearInterval(pollTimer)
      pollTimer = 0
    }
  }
}
