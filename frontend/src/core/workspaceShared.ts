export type PermissionMode = 'ask' | 'project' | 'autonomous'

export type WorkspaceAttachment = {
  kind: 'folder' | 'file'
  path: string
  name: string
  label?: string
  description?: string
  previewUrl?: string
}

export const ALWAYS_ON_TOOLS = [
  'web_search', 'web_fetch', 'shell_cmd', 'shell_powershell',
  'git_status', 'git_diff', 'git_commit',
]

export const permissionLabels: Record<PermissionMode, string> = {
  ask: 'Solicitar aprobación',
  project: 'Aprobar por mí',
  autonomous: 'Acceso completo',
}

export function normalizePermission(value?: string | null): PermissionMode {
  if (value === 'project' || value === 'autonomous') return value
  return 'ask'
}

export function readStoredPermission(): PermissionMode {
  return normalizePermission(localStorage.getItem('estarus_permission') || 'project')
}

export function estimateTokens(text: string) {
  const clean = text.trim()
  if (!clean) return 0
  return Math.max(1, Math.ceil([...clean].length / 4))
}

export function estimateThreadTokens(messages: Array<{ role?: string; content?: string; tool_name?: string; tool_title?: string }>) {
  return messages.reduce((sum, message) => {
    const raw = String(message.content || '')
    const thought = message.tool_name === 'thought' || /pensó/i.test(String(message.tool_title || ''))
    const text = thought && raw.length > 800 ? raw.slice(0, 800) : raw
    return sum + estimateTokens(text)
  }, 0)
}

export function formatTokenCount(tokens: number) {
  return Math.max(0, Math.round(tokens)).toLocaleString('es-ES')
}

export function baseName(path: string) {
  const parts = path.replace(/\\/g, '/').split('/')
  return parts[parts.length - 1] || path
}

export function tempId(prefix: string) {
  return `${prefix}-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`
}

export const ACTIVE_SESSION_KEY = 'estarus_active_session'
export const DRAFT_STORE_KEY = 'estarus_composer_drafts'
export const THREAD_SCROLL_KEY = 'estarus_thread_scroll'
const THREAD_SCROLL_MAX = 80

export function rememberActiveSession(id: string) {
  const value = id.trim()
  if (!value) localStorage.removeItem(ACTIVE_SESSION_KEY)
  else localStorage.setItem(ACTIVE_SESSION_KEY, value)
}

export function readActiveSession() {
  return (localStorage.getItem(ACTIVE_SESSION_KEY) || '').trim()
}

export type ThreadScrollPos = {
  top: number
  stick: boolean
  height: number
  at?: number
}

export function readThreadScroll(sessionId?: string | null): ThreadScrollPos | null {
  const id = (sessionId || '').trim()
  if (!id) return null
  try {
    const raw = localStorage.getItem(THREAD_SCROLL_KEY)
    if (!raw) return null
    const store = JSON.parse(raw) as Record<string, ThreadScrollPos>
    const value = store[id]
    if (!value || typeof value.top !== 'number') return null
    return value
  } catch {
    return null
  }
}

export function writeThreadScroll(sessionId: string | null | undefined, pues: ThreadScrollPos) {
  const id = (sessionId || '').trim()
  if (!id) return
  try {
    const raw = localStorage.getItem(THREAD_SCROLL_KEY)
    const store = (raw ? JSON.parse(raw) : {}) as Record<string, ThreadScrollPos>
    store[id] = {
      top: Math.max(0, pues.top),
      stick: !!pues.stick,
      height: Math.max(0, pues.height),
      at: Date.now(),
    }
    const ids = Object.keys(store)
    if (ids.length > THREAD_SCROLL_MAX) {
      ids.sort((a, b) => (store[a].at || 0) - (store[b].at || 0))
      for (const extra of ids.slice(0, ids.length - THREAD_SCROLL_MAX)) delete store[extra]
    }
    localStorage.setItem(THREAD_SCROLL_KEY, JSON.stringify(store))
  } catch {
    /* ignore quota / private mode */
  }
}

function draftSlot(sessionId?: string | null) {
  const value = (sessionId || '').trim()
  return value || '__new__'
}

export function readComposerDraft(sessionId?: string | null) {
  try {
    const raw = localStorage.getItem(DRAFT_STORE_KEY)
    if (!raw) return ''
    const store = JSON.parse(raw) as Record<string, string>
    const value = store[draftSlot(sessionId)]
    return typeof value === 'string' ? value : ''
  } catch {
    return ''
  }
}

export function writeComposerDraft(sessionId: string | null | undefined, text: string) {
  try {
    const raw = localStorage.getItem(DRAFT_STORE_KEY)
    const store = raw ? JSON.parse(raw) as Record<string, string> : {}
    const key = draftSlot(sessionId)
    if (!text.trim()) delete store[key]
    else store[key] = text
    localStorage.setItem(DRAFT_STORE_KEY, JSON.stringify(store))
  } catch {
    /* ignore quota / private mode */
  }
}

export function clearComposerDraft(sessionId?: string | null) {
  writeComposerDraft(sessionId, '')
}

export type ChatProviderHint = {
  active_provider?: string
  centralita_configured?: boolean
  estarus_running?: boolean
  lmstudio_running?: boolean
  active_model?: string
  estarus_models?: { key?: string }[]
}

export function formatUserError(reason: unknown): string {
  let text = ''
  if (reason instanceof Error) text = reason.message
  else text = String(reason ?? '')
  text = text.replace(/^Error:\s*/i, '').trim()
  if (!text) return 'Ha ocurrido un error.'
  const chars = [...text]
  const first = chars[0]
  if (first && first !== first.toUpperCase()) {
    chars[0] = first.toUpperCase()
    text = chars.join('')
  }
  return text
}

function isEstarusGGUFModel(state: ChatProviderHint | null | undefined, model: string): boolean {
  const key = (model || '').trim()
  if (!key) return false
  return (state?.estarus_models || []).some((item) => item.key === key)
}

export function shouldPreferCentralita(state: ChatProviderHint | null | undefined): boolean {
  if (!state?.centralita_configured) return false
  const provider = (state.active_provider || '').trim().toLowerCase()
  if (provider === 'centralita') return true
  if (provider === 'lmstudio' && state.lmstudio_running) return false
  if (provider === 'estarus' && state.estarus_running) return false
  if (isEstarusGGUFModel(state, state.active_model || '')) return false
  return true
}

export function resolveChatProvider(state: ChatProviderHint | null | undefined): string {
  const raw = (state?.active_provider || '').trim().toLowerCase()
  if (raw === 'estarus' && shouldPreferCentralita(state)) return 'centralita'
  if (raw === 'centralita' || raw === 'lmstudio' || raw === 'estarus') return raw
  if (state?.centralita_configured) return 'centralita'
  return 'estarus'
}

export function stripThinkMarkup(text: string): string {
  return String(text || '').replace(/<\/?(?:think|redacted_thinking|reasoning)>/gi, '')
}


