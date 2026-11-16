import { describe, expect, it } from 'vitest'
import { resolveScopedSelectHost } from '../core/scopedSelect'
import { collapseActivityMessages, formatActivityElapsed, activityElapsedMs, groupThreadMessages, isSelectAllChord, liveThoughtWindow, toolKind, visibleDiffLines, type ActivityMessage } from './ToolActivity'
import { resolveScopedSelectHost } from '../core/scopedSelect'

function row(id: string, name: string, title: string, content = ''): ActivityMessage {
  return {
    id,
    role: 'tool',
    content,
    tool_name: name,
    tool_title: title,
  } as ActivityMessage
}

describe('tool activity', () => {
	it('separates merged thoughts with labels and grows the same thought instead of dropping it', () => {
    const got = collapseActivityMessages([
      row('t1', 'thought', 'Pensó', 'The file exists and is corrupted.'),
      row('t2', 'thought', 'Pensó', 'The file exists and is corrupted. More plan.'),
      row('t3', 'thought', 'Pensó', 'Voy a llamar write_file ahora.'),
    ])
    expect(got).toHaveLength(1)
    expect(got[0].content).toContain('── pensamiento')
    expect(got[0].content).toContain('More plan.')
    expect(got[0].content).toContain('Voy a llamar write_file ahora.')
  })

  it('keeps every distinct thought and matches the ×N badge', () => {
    const rows = Array.from({ length: 8 }, (_, i) =>
      row(`t${i}`, 'thought', 'Pensó', `Plan distintivo número ${i}: voy a editar la sección ${i}.`),
    )
    const got = collapseActivityMessages(rows)
    expect(got).toHaveLength(1)
    expect(got[0].repeat).toBe(8)
    expect(got[0].content).toContain('Plan distintivo número 0')
    expect(got[0].content).toContain('Plan distintivo número 7')
    expect(got[0].content).toContain('── pensamiento 8 ──')
  })

  it('classifies grep as search, not read', () => {
    expect(toolKind('grep', 'Buscar en archivos')).toBe('search')
    expect(toolKind('find', 'Buscar archivos')).toBe('search')
    expect(toolKind('read_file', 'Leer archivo')).toBe('read')
  })

  it('keeps each thought and edit, collapses consecutive reads', () => {
    const got = collapseActivityMessages([
      row('1', 'thought', 'Pensó', 'plan A'),
      row('2', 'read_file', 'Leer archivo', 'Ruta: a.html'),
      row('3', 'read_file', 'Leer archivo', 'Ruta: b.html'),
      row('4', 'apply_patch', 'Aplicar parche', 'Ruta: b.html'),
      row('5', 'thought', 'Pensó', 'plan B'),
    ])
    expect(got).toHaveLength(4)
    expect(got[1].repeat).toBe(2)
    expect(got[1].content).toContain('b.html')
    expect(got.map((item) => item.tool_name)).toEqual(['thought', 'read_file', 'apply_patch', 'thought'])
  })

  it('collapses greps but keeps recent match bodies visible', () => {
    const greps = Array.from({ length: 5 }, (_, i) =>
      row(`g${i}`, 'grep', 'Buscar en archivos', `index.html:${i}: match-${i}`),
    )
    const got = collapseActivityMessages(greps)
    expect(got).toHaveLength(1)
    expect(got[0].repeat).toBe(5)
    expect(toolKind(got[0].tool_name || '', got[0].tool_title || '')).toBe('search')
    expect(got[0].content).toContain('match-2')
    expect(got[0].content).toContain('match-3')
    expect(got[0].content).toContain('match-4')
    expect(got[0].content).not.toContain('match-0')
  })

  it('collapses shell spam but keeps recent command bodies', () => {
    const shells = [
      { ...row('s1', 'run_powershell', 'PowerShell', 'out-1'), preview: 'Set-Content a' },
      { ...row('s2', 'run_powershell', 'PowerShell', 'out-2'), preview: 'Set-Content b' },
      { ...row('s3', 'run_powershell', 'PowerShell', 'out-3'), preview: 'Set-Content c' },
    ]
    const got = collapseActivityMessages(shells)
    expect(got).toHaveLength(1)
    expect(got[0].repeat).toBe(3)
    expect(got[0].content).toContain('Set-Content')
    expect(got[0].content).toContain('out-3')
  })

  it('groups patches of the same file even with thoughts in between', () => {
    const got = collapseActivityMessages([
      row('w', 'write_file', 'Escribir', 'Ruta: C:\\tmp\\pagoda.html'),
      row('t1', 'thought', 'Pensó', 'esqueleto'),
      row('e1', 'apply_patch', 'Aplicar parche', 'Ruta: C:\\tmp\\pagoda.html'),
      row('t2', 'thought', 'Pensó', 'jardín'),
      row('e2', 'apply_patch', 'Aplicar parche', 'Ruta: C:\\tmp\\pagoda.html'),
      row('e3', 'edit_file', 'Editar archivo', 'Ruta: C:\\tmp\\pagoda.html'),
    ])
    const names = got.map((item) => item.tool_name)
    expect(names[0]).toBe('write_file')
    expect(names[1]).toBe('thought')
    expect(names[3]).toBe('thought')
    expect(toolKind(names[2] || '', '')).toBe('edit')
    expect(got[2].repeat).toBe(3)
    expect(got[1].content).toContain('esqueleto')
    expect(got[3].content).toContain('jardín')
  })

  it('does not merge patches of different files', () => {
    const got = collapseActivityMessages([
      row('e1', 'apply_patch', 'Aplicar parche', 'Ruta: C:\\tmp\\a.html'),
      row('e2', 'apply_patch', 'Aplicar parche', 'Ruta: C:\\tmp\\b.html'),
    ])
    expect(got).toHaveLength(2)
    expect(got[0].repeat).toBeUndefined()
  })

  it('groups partial writes of the same file', () => {
    const got = collapseActivityMessages([
      row('w1', 'write_file', 'Escribir', 'Ruta: C:\\tmp\\pagoda.html\nescritura parcial'),
      row('w2', 'write_file', 'Escribir', 'Ruta: C:\\tmp\\pagoda.html\nescritura parcial'),
    ])
    expect(got).toHaveLength(1)
    expect(got[0].repeat).toBe(2)
  })

  it('keeps the full thought while it is running', () => {
    const long = 'a'.repeat(4000)
    expect(liveThoughtWindow(long, true, 2800)).toBe(long)
    expect(liveThoughtWindow('corto', true)).toBe('corto')
    expect(liveThoughtWindow(long, false, 2800)).toBe(long)
  })

  it('drops stub thoughts like it.', () => {
    const got = collapseActivityMessages([
      row('t', 'thought', 'Pensó', 'it.'),
      row('w', 'write_file', 'Escribir', 'Ruta: C:\\tmp\\pagoda.html'),
    ])
    expect(got.map((item) => item.tool_name)).toEqual(['write_file'])
  })

  it('drops truncated placeholder edits from the activity log', () => {
    const junk = row('e1', 'apply_patch', 'Aplicar parche', 'Ruta: C:\\tmp\\a.html\n[TRUNCATED_BY_MAX_TOKENS]')
    junk.details = '@@\n- <!-- CONTINUE -->\n+ [TRUNCATED_BY_MAX_TOKENS]'
    const real = row('e2', 'apply_patch', 'Aplicar parche', 'Ruta: C:\\tmp\\a.html')
    real.details = '@@\n+function makeVoxelMesh() {}'
    const got = collapseActivityMessages([junk, real])
    expect(got).toHaveLength(1)
    expect(got[0].details).toContain('makeVoxelMesh')
    expect(got[0].details).not.toContain('TRUNCATED_BY_MAX_TOKENS')
  })

  it('shows the latest diff lines, not the beginning of a long merge', () => {
    expect(visibleDiffLines(['a', 'b', 'c', 'd'], 2)).toEqual(['c', 'd'])
    expect(visibleDiffLines(['a', 'b'], 80)).toEqual(['a', 'b'])
  })

  it('detects Ctrl+A', () => {
    expect(isSelectAllChord({ ctrlKey: true, metaKey: false, key: 'a' })).toBe(true)
    expect(isSelectAllChord({ ctrlKey: false, metaKey: false, key: 'a' })).toBe(false)
  })

  it('scopes select-all host lookup to one activity row body', () => {
    expect(typeof resolveScopedSelectHost).toBe('function')
    expect(resolveScopedSelectHost(null)).toBeNull()
    expect(resolveScopedSelectHost(null)).toBeNull()
  })

  it('breaks Acciones groups at every visible comment, keeping chronology', () => {
    const got = groupThreadMessages([
      { role: 'user', content: 'No veo el cambio', created_at: '2026-08-19T01:00:00.000Z' },
      { role: 'tool', tool_name: 'thought' },
      { role: 'tool', tool_name: 'read_file' },
      { role: 'assistant', content: "There's only one file, index.html. Let's read it." },
      { role: 'tool', tool_name: 'grep' },
      { role: 'assistant', content: '## Qué es\nUna página de Mesopotamia.' },
    ])
    // La narración visible del turno corta el bloque de Acciones: el orden es
    // el del turno, no un grupo gigante que se trague todo lo dicho.
    expect(got.map((item) => item.kind)).toEqual(['single', 'tools', 'single', 'tools', 'single'])
    expect(got[1]?.kind === 'tools' && got[1].messages).toHaveLength(2)
    expect(got[1]?.kind === 'tools' && got[1].startedAt).toBe('2026-08-19T01:00:00.000Z')
    expect(got[2]?.kind === 'single' && got[2].message.content).toContain('index.html')
    expect(got[3]?.kind === 'tools' && got[3].messages).toHaveLength(1)
    expect(got[4]?.kind === 'single' && got[4].message.content).toContain('Qué es')
  })

  it('places the narration in chronological order between tools', () => {
    const got = groupThreadMessages([
      { role: 'user', content: 'arregla el html' },
      { role: 'tool', tool_name: 'thought' },
      { role: 'assistant', content: 'Voy a revisar el HTML de la carpeta.' },
      { role: 'tool', tool_name: 'read_file' },
      { role: 'assistant', content: 'Ya tengo el mapa completo del proyecto.' },
      { role: 'tool', tool_name: 'grep' },
      { role: 'assistant', content: 'No se terminó. Archivo en disco: index.html. Revisa Acciones.' },
    ])
    expect(got.map((item) => item.kind)).toEqual(['single', 'tools', 'single', 'tools', 'single', 'tools', 'single'])
    expect(got[1]?.kind === 'tools' && got[1].messages.map((row) => row.tool_name)).toEqual(['thought'])
    expect(got[2]?.kind === 'single' && got[2].message.content).toContain('revisar el HTML')
    expect(got[3]?.kind === 'tools' && got[3].messages.map((row) => row.tool_name)).toEqual(['read_file'])
    expect(got[5]?.kind === 'tools' && got[5].messages.map((row) => row.tool_name)).toEqual(['grep'])
    expect(got[6]?.kind === 'single' && got[6].message.content).toContain('No se terminó')
  })

  it('classifies thinking as thought, never as narration', () => {
    expect(toolKind('thought', 'Pensó', 'Voy a leer index.html.')).toBe('thought')
    expect(toolKind('read_file', 'Leer', 'index.html')).toBe('read')
  })

  it('formats Acciones elapsed as m:ss', () => {
    expect(formatActivityElapsed(0)).toBe('0:00')
    expect(formatActivityElapsed(4000)).toBe('0:04')
    expect(formatActivityElapsed(65000)).toBe('1:05')
  })

  it('keeps elapsed from the wall clock when tool stamps collapse', () => {
    const stamp = '2026-08-19T01:00:00.000Z'
    const start = Date.parse(stamp)
    const msgs: ActivityMessage[] = [
      { id: '1', role: 'tool', content: 'a', created_at: stamp },
      { id: '2', role: 'tool', content: 'b', created_at: stamp },
    ]
    expect(activityElapsedMs({
      messages: msgs,
      live: false,
      now: start + 120000,
      startedAt: stamp,
      wallStart: start,
      wallEnd: start + 125000,
    })).toBe(125000)
    expect(formatActivityElapsed(125000)).toBe('2:05')
  })
})
