import { describe, expect, it } from 'vitest'
import { attachLiveFileDetails, freezeLiveThought, isCancelRecapMessage, isMidTurnSpokenAside, leftoverLiveTimeline, leftoverLiveTools, leftoverSpokenAsides, mergeBufferedDelta, startsLikeFormingAside, type LiveToolMessage } from './agentLive'

function tool(partial: Partial<LiveToolMessage> & Pick<LiveToolMessage, 'id' | 'content'>): LiveToolMessage {
  return {
    role: 'tool',
    created_at: 't',
    ...partial,
  }
}

describe('agent live tools', () => {
  it('keeps a write preview as live draft, not as a finished Borrador card', () => {
    const rows = [
      tool({ id: 'tool-running', content: 'Ruta: C:\\tmp\\a.html\n\n+hi', tool_name: 'write_file', tool_title: 'Borrador', running: true, draft: true }),
    ]
    const frozen = freezeLiveThought(rows, '', true)
    const running = frozen.find((item) => item.id === 'tool-running')
    expect(running?.running).toBe(true)
    expect(running?.draft).toBe(true)
    const dropped = freezeLiveThought(rows, '', false)
    expect(dropped.some((item) => item.id === 'tool-running' || item.draft)).toBe(false)
    expect(dropped.some((item) => String(item.details || item.content).includes('+hi'))).toBe(true)
  })

  it('does not leftover draft previews once the write is persisted', () => {
    const live = [
      tool({ id: 'tool-running', content: 'Ruta: C:\\tmp\\a.html\n\n+hi', tool_name: 'write_file', tool_title: 'Borrador', running: true, draft: true }),
      tool({ id: 'tool-1', content: 'Escrito correctamente.\nRuta: C:\\tmp\\a.html', tool_name: 'write_file', tool_title: 'Escribir archivo' }),
    ]
    const leftover = leftoverLiveTools(live, {
      messages: [{ role: 'tool', tool_name: 'write_file', content: 'Escrito correctamente.\nRuta: C:\\tmp\\a.html', details: '@@\n+hi' }],
    })
    expect(leftover).toHaveLength(0)
  })

  it('keeps the live code window in history when the persisted write has no diff', () => {
    const live = [
      tool({
        id: 'tool-running',
        content: 'Ruta: C:\\tmp\\tetris.html',
        details: '@@ edit tetris.html @@\n+<canvas></canvas>',
        tool_name: 'write_file',
        tool_title: 'Creando',
        running: true,
        draft: true,
      }),
    ]
    const frozen = freezeLiveThought(live, '', false)
    const leftover = leftoverLiveTools(frozen, {
      messages: [{ role: 'tool', tool_name: 'write_file', content: 'Escrito correctamente.\nRuta: C:\\tmp\\tetris.html' }],
    })
    expect(leftover.some((item) => String(item.details || '').includes('<canvas>'))).toBe(true)
  })

  it('keeps thoughts and edits after freeze so Stop does not wipe the thread', () => {
    const live = [
      tool({ id: 'tool-thinking', content: 'voy a montar la pagoda', tool_name: 'thought', tool_title: 'Pensando', running: true }),
      tool({ id: 'tool-1', content: 'Parche aplicado.\nRuta: C:\\tmp\\index.html', tool_name: 'apply_patch', tool_title: 'Aplicar parche' }),
    ]
    const frozen = freezeLiveThought(live, 'voy a montar la pagoda', false)
    const leftover = leftoverLiveTools(frozen, { messages: [] })
    expect(leftover.some((item) => item.tool_name === 'thought' && item.content.includes('pagoda'))).toBe(true)
    expect(leftover.some((item) => item.tool_name === 'apply_patch')).toBe(true)
  })

  it('keeps spanish asides and drops english narration from leftover chat', () => {
    const asides = [
      tool({ id: 'aside-1', role: 'assistant', content: 'Voy a crear la pagoda en un HTML.' }),
      tool({ id: 'aside-2', role: 'assistant', content: "There's only one file, index.html. Let's read it." }),
      tool({ id: 'aside-3', role: 'assistant', content: 'La carpeta tiene un index.html con una escena.' }),
    ]
    const kept = leftoverSpokenAsides(asides, { messages: [] })
    expect(kept.map((item) => item.id)).toEqual(['aside-1', 'aside-3'])
  })

  it('keeps spanish comments even if they mention a tool name', () => {
    expect(isMidTurnSpokenAside('Voy a llamar write_file ahora.')).toBe(false)
    expect(isMidTurnSpokenAside("There's only one file, index.html. Let's read it.")).toBe(true)
  })

  it('hides a forming english aside before its first word lands', () => {
    // Prefijo estricto de un marcador del harness: se espera a que la frase se
    // complete y el filtro fuerte decida. Las palabras españolas ("La", "Los")
    // o con tilde nunca son retazo; si más adelante el texto se vuelve
    // español, la palabra española lo rescata y se pinta.
    expect(startsLikeFormingAside('L')).toBe(true)
    expect(startsLikeFormingAside('let')).toBe(true)
    expect(startsLikeFormingAside("i'")).toBe(true)
    expect(startsLikeFormingAside('La')).toBe(false)
    expect(startsLikeFormingAside('Leo')).toBe(false)
    expect(startsLikeFormingAside('Voy')).toBe(false)
    expect(startsLikeFormingAside('Aquí va')).toBe(false)
    // El marcador completo no es «en formación»: lo caza isMidTurnSpokenAside.
    expect(startsLikeFormingAside('oops')).toBe(false)
    expect(startsLikeFormingAside("there's only one file")).toBe(false)
  })

  it('does not put a cancel recap into the chat timeline', () => {
    const recap = 'Cancelado. El trabajo no se terminó.\n\nHasta aquí:\n• Leer archivo'
    expect(isCancelRecapMessage(recap)).toBe(true)
    const live = [
      tool({ id: 't1', content: 'voy a leer el html', tool_name: 'thought', tool_title: 'Pensó' }),
      tool({ id: 'a1', role: 'assistant', content: recap }),
    ]
    const leftover = leftoverLiveTimeline(live, { messages: [] })
    expect(leftover.some((item) => item.role === 'assistant')).toBe(false)
  })

  it('keeps leftover timeline order: thought, narration, then tool', () => {
    const live = [
      tool({ id: 't1', content: 'voy a leer el html', tool_name: 'thought', tool_title: 'Pensó' }),
      tool({ id: 'a1', role: 'assistant', content: 'El archivo está intacto.' }),
      tool({ id: 'r1', content: 'Ruta: index.html', tool_name: 'read_file', tool_title: 'Leer' }),
    ]
    const leftover = leftoverLiveTimeline(live, { messages: [] })
    // La narración visible ya no se esconde en Acciones: se queda en su punto
    // cronológico del hilo (pensó → dijo → leyó), no aplastada entre tools.
    expect(leftover.map((item) => item.role)).toEqual(['tool', 'assistant', 'tool'])
    expect(leftoverLiveTools(live, { messages: [] }).some((item) => item.role === 'assistant')).toBe(false)
  })

  it('copies live code onto a persisted write that lost its diff', () => {
    const live = [
      tool({
        id: 'tool-running',
        content: 'Ruta: C:\\tmp\\a.html',
        details: '@@ edit a.html @@\n+hello',
        tool_name: 'write_file',
        running: true,
        draft: true,
      }),
    ]
    const attached = attachLiveFileDetails(
      [{ role: 'tool' as const, tool_name: 'write_file', content: 'Escrito correctamente.\nRuta: C:\\tmp\\a.html' }],
      live,
    )
    expect(attached[0]?.details).toContain('+hello')
  })
})

describe('mergeBufferedDelta (re-emission guard)', () => {
  it('replace wins, no questions asked', () => {
    expect(mergeBufferedDelta('texto viejo cualquiera', 'texto nuevo', true)).toBe('texto nuevo')
  })
  it('appends ordinary tokens', () => {
    expect(mergeBufferedDelta('Creo el ', 'archivo', false)).toBe('Creo el archivo')
  })
  it('drops an already-contained long re-emission', () => {
    const buffer = 'Antes de empezar necesito leer el fichero para saber qué hay dentro, '
    expect(mergeBufferedDelta(buffer, buffer, false)).toBe(buffer)
  })
  it('drops a re-emission with different whitespace but same words', () => {
    const buffer = 'primera   parte\n del   mensaje'
    expect(mergeBufferedDelta(buffer, 'primera parte del mensaje', false)).toBe(buffer)
  })
  it('promotes the superset re-emission (no replace flag) over the buffer', () => {
    const buffer = 'primera parte del mensaje'
    const superset = buffer + ', y sigo con el resto del texto hasta pasar del umbral'
    expect(mergeBufferedDelta(buffer, superset, false)).toBe(superset)
  })
  it('lets short repeats through (legit tokens)', () => {
    expect(mergeBufferedDelta('abab', 'ab', false)).toBe('ababab')
  })
  it('keeps the buffer when the delta is empty', () => {
    expect(mergeBufferedDelta('texto', '', false)).toBe('texto')
  })
})
