import { tempId } from './workspaceShared'

export type LiveToolMessage = {
  id: string
  role: 'user' | 'assistant' | 'tool'
  content: string
  details?: string
  created_at: string
  tool_name?: string
  tool_title?: string
  preview?: string
  running?: boolean
  draft?: boolean
}

export function liveFilePath(item: { content?: string; details?: string }): string {
  const blob = [item.content, item.details].filter(Boolean).join('\n')
  const ruta = blob.match(/Ruta(?: original)?:\s*(.+)/i)
  if (ruta?.[1]) return ruta[1].trim().replace(/[.\s]+$/, '').replace(/\//g, '\\').toLowerCase()
  const win = blob.match(/[A-Za-z]:\\[^\s\n]+/)
  return (win?.[0] || '').replace(/\//g, '\\').toLowerCase()
}

function liveDiffBody(item: { content?: string; details?: string }): string {
  const details = String(item.details || '').trim()
  if (details.includes('@@')) return details
  const blob = [item.content, item.details].filter(Boolean).join('\n')
  const idx = blob.search(/^@@/m)
  return idx >= 0 ? blob.slice(idx).trim() : ''
}

function settleRunningPreview(running: LiveToolMessage): LiveToolMessage | null {
  const diff = liveDiffBody(running)
  const path = liveFilePath(running)
  const body = String(running.content || '').trim()
  const code = diff || (/\n[+-]/.test(`\n${body}`) ? body : String(running.details || '').trim())
  if (!code && body.length < 8) return null
  const name = running.tool_name || 'write_file'
  const isEdit = /apply_patch|edit_file/i.test(name)
  return {
    id: tempId('tool'),
    role: 'tool',
    content: path ? `Ruta: ${path}` : body,
    details: code || undefined,
    preview: path.split(/[/\\]/).pop() || running.preview,
    tool_name: name,
    tool_title: isEdit ? 'Editado' : 'Creado',
    created_at: running.created_at,
  }
}

export function stopRunningRows(rows: LiveToolMessage[]): LiveToolMessage[] {
  if (!rows.some((item) => item.running)) return rows
  return rows.map((item) => (item.running ? { ...item, running: false } : item))
}

export function freezeLiveThought(
  rows: LiveToolMessage[],
  liveThought: string,
  keepRunningPreview = true,
): LiveToolMessage[] {
  const live = rows.find((item) => item.id === 'tool-thinking')
  const running = rows.find((item) => item.id === 'tool-running')
  const rest = rows.filter((item) => item.id !== 'tool-thinking' && item.id !== 'tool-running')
  const text = String(liveThought || live?.content || '').trim()
  if (text.length >= 4 && !rest.some((item) => item.tool_name === 'thought' && item.content === text)) {
    rest.push({
      id: tempId('tool'),
      role: 'tool',
      content: text,
      tool_name: 'thought',
      tool_title: 'Pensó',
      created_at: new Date().toISOString(),
    })
  }
  if (running && String(running.content || running.details || '').trim().length >= 4) {
    if (keepRunningPreview) {
      rest.push({
        ...running,
        id: 'tool-running',
        running: true,
        draft: true,
        tool_title: running.tool_title || 'Borrador',
      })
    } else {
      const settled = settleRunningPreview(running)
      const path = settled ? liveFilePath(settled) : ''
      if (settled) {
        const idx = path
          ? rest.findIndex((item) => liveFilePath(item) === path && /write_file|apply_patch|edit_file/i.test(item.tool_name || ''))
          : -1
        if (idx >= 0 && !liveDiffBody(rest[idx])) {
          rest[idx] = { ...rest[idx], details: settled.details || rest[idx].details }
        } else if (idx < 0) {
          rest.push(settled)
        }
      }
    }
  }
  return rest
}

export function isCancelRecapMessage(text: string): boolean {
  return /^cancelado\.\s*el trabajo no se terminó/i.test(String(text || '').trim())
}

const normalizeDeltaText = (text: string) => text.replace(/\s+/g, ' ').trim()

/**
 * Une el delta entrante con el búfer en vivo del turno.
 * - replace: el motor manda el texto completo, manda él.
 * - Delta largo ya contenido en el búfer (normalizando espacios): es una
 *   re-emisión del bloque, se descarta (no se duplica).
 * - Delta largo que contiene el búfer entero: el motor re-emitió todo desde
 *   un punto anterior sin la bandera replace; el delta (superconjunto) pasa
 *   a ser el búfer, si no el texto antiguo se pegaría dos veces.
 * - Lo demás se concatena: son tokens legítimos del stream.
 */
export function mergeBufferedDelta(prev: string, delta: string, replace: boolean): string {
  if (replace) return delta
  if (!delta) return prev
  if (delta.length >= 24) {
    const a = normalizeDeltaText(prev)
    const b = normalizeDeltaText(delta)
    if (a && b && a.includes(b)) return prev
    if (a.length >= 24 && b.includes(a)) return delta
  }
  return prev + delta
}

const ASIDE_MARKERS = [
  'oops', 'let me ', "let's ", 'i’ll ', "i'll ", 'i will ', 'i need to',
  "there's ", 'there is only', 'only one file', "let's read",
  'apply_patch', 'write_file', 'estarus_continue', '<!-- continue -->',
]

export function isMidTurnSpokenAside(text: string): boolean {
  const raw = String(text || '').trim()
  if (raw.length < 4) return true
  const lower = raw.toLowerCase()
  if (/^(listo|hecho|he creado|he editado|he escrito|voy a |sigo |ahora |empiezo )\b/.test(lower)) return false
  if (/[áéíóúñ¿¡]/.test(raw) || /\b(el|la|los|las|de|que|con|una|por|para|voy)\b/.test(lower)) {
    return false
  }
  return ASIDE_MARKERS.some((marker) => lower.includes(marker))
}

/**
 * El texto del turno en ciernes todavía no tiene pinta de narración: es un
 * prefijo estricto de un marcador del harness, sin palabras españolas. Sirve
 * para no pintar el retazo de inglés mientras el delta va llegando — cuando
 * la frase se complete, isMidTurnSpokenAside ya la caza (o deja de serlo y
 * se pinta normal).
 */
export function startsLikeFormingAside(text: string): boolean {
  const lower = String(text || '').trim().toLowerCase()
  if (!lower) return false
  if (/[áéíóúñ¿¡]/.test(text) || /\b(el|la|los|las|de|que|con|una|por|para|voy)\b/.test(lower)) return false
  return ASIDE_MARKERS.some((marker) => marker.length > lower.length && marker.startsWith(lower))
}

export function leftoverSpokenAsides(
  asides: LiveToolMessage[],
  persisted: { messages?: Array<{ role?: string; content?: string }> } | null,
): LiveToolMessage[] {
  const seen = new Set(
    (persisted?.messages || [])
      .filter((item) => item.role === 'assistant')
      .map((item) => String(item.content || '').trim()),
  )
  return asides.filter((item) => {
    const body = String(item.content || '').trim()
    if (body.length < 4) return false
    if (isCancelRecapMessage(body) || isMidTurnSpokenAside(body)) return false
    if (seen.has(body)) return false
    seen.add(body)
    return true
  })
}

export function leftoverLiveTools(
  live: LiveToolMessage[],
  persisted: { messages?: Array<{ role?: string; tool_name?: string; content?: string; details?: string }> } | null,
): LiveToolMessage[] {
  const seen = new Set(
    (persisted?.messages || [])
      .filter((item) => item.role === 'tool')
      .map((item) => `${item.tool_name || ''}\n${String(item.content || '').trim()}`),
  )
  const persistedPathsWithDiff = new Set(
    (persisted?.messages || [])
      .filter((item) => item.role === 'tool' && String(item.details || '').includes('@@'))
      .map((item) => liveFilePath(item))
      .filter(Boolean),
  )
  return live
    .filter((item) => (
      item.role === 'tool'
      && item.id !== 'tool-thinking'
      && item.id !== 'tool-running'
      && !item.draft
      && !item.running
      && !/borrador/i.test(item.tool_title || '')
    ))
    .filter((item) => {
      const body = String(item.content || '').trim()
      if (body.length < 4 && !String(item.details || '').trim()) return false
      const path = liveFilePath(item)
      if (path && persistedPathsWithDiff.has(path)) return false
      const key = `${item.tool_name || ''}\n${body}`
      if (seen.has(key)) return false
      seen.add(key)
      return true
    })
}

export function attachLiveFileDetails<T extends { role?: string; content?: string; details?: string; tool_name?: string }>(
  messages: T[],
  live: LiveToolMessage[],
): T[] {
  const byPath = new Map<string, string>()
  for (const item of live) {
    const path = liveFilePath(item)
    const blob = [item.content, item.details].filter(Boolean).join('\n')
    const idx = blob.search(/^@@/m)
    const diff = String(item.details || '').includes('@@')
      ? String(item.details)
      : (idx >= 0 ? blob.slice(idx).trim() : '')
    if (path && diff) byPath.set(path, diff)
  }
  if (byPath.size === 0) return messages
  return messages.map((item) => {
    if (item.role !== 'tool' || String(item.details || '').includes('@@')) return item
    const path = liveFilePath(item)
    const diff = path ? byPath.get(path) : ''
    if (!diff) return item
    return { ...item, details: diff }
  })
}

export function leftoverLiveTimeline(
  live: LiveToolMessage[],
  persisted: { messages?: Array<{ role?: string; tool_name?: string; content?: string; details?: string }> } | null,
): LiveToolMessage[] {
  const asides = leftoverSpokenAsides(live.filter((item) => item.role === 'assistant'), persisted)
  const tools = leftoverLiveTools(live, persisted)
  const keep = new Set([...asides, ...tools].map((item) => item.id))
  return live.filter((item) => keep.has(item.id))
}
