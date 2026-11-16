import { splitFrontmatter, stripHiddenComments } from './wikilinks'
import { detectFencedBlocks } from './codefences'

/**
 * Llistes de xeres al estilo de Obsidian: `- [ ] facer` y `- [x] fecho`.
 * Puro y ensin pantalla: la vista pinta les caxes, el contador alimienta
 * la barra de métricas de la ficha.
 */
export type TaskLine = { checked: boolean; text: string; indent: number }
export type TaskTotals = { done: number; total: number }

// Les fontes con corchetes fáense con new RegExp (regla de la casa col
// escáner de literales de esbuild). El tintero de «-» o «+» está soportáo.
const TASK_RE = new RegExp('^(\\s*)([-*+])\\s+\\[( |x|X)\\]\\s+(.+)$')
const BOX_RE = new RegExp('\\[([ xX])\\]')

/** Diz si la llinia es una xera; null si nun lo es (`- []` ensin
 * carácter dientro tampoco val, como no Obsidian). */
export function parseTaskLine(line: string): TaskLine | null {
  const match: RegExpExecArray | null = TASK_RE.exec(String(line ?? ''))
  if (!match) return null
  return {
    checked: match[3] === 'x' || match[3] === 'X',
    text: match[4].trim().split(/\s+/).join(' '),
    indent: match[1].length,
  }
}

/** Vuelta-y-xira la caixa manteniendo'l resto de la llinia tal cual.
 * Les no-xeres cálquense tales que vienen (devuélvese la mesma cadena). */
export function toggleTaskLine(line: string): string {
  const task = parseTaskLine(line)
  if (!task) return String(line ?? '')
  return String(line).replace(BOX_RE, task.checked ? '[ ]' : '[x]')
}

/** Cuenta xeres de tola nota: frontmatter y `%%escondidos%%` fora, como
 * en toles les contees de la casa. Les xeres dientro de cerrado de código
 * son lliterales y nun cuenten (mesmo criterio que la vista previa). */
export function countTasks(content: string): TaskTotals {
  const body = stripHiddenComments(splitFrontmatter(String(content ?? '')).body)
  const lines = body.replace(/\r\n?/g, '\n').split('\n')
  const fenced = new Set<number>()
  for (const block of detectFencedBlocks(lines)) {
    for (let k = block.start; k < block.end; k++) fenced.add(k)
  }
  let done = 0
  let total = 0
  for (let index = 0; index < lines.length; index++) {
    if (fenced.has(index)) continue
    const task = parseTaskLine(lines[index])
    if (!task) continue
    total++
    if (task.checked) done++
  }
  return { done, total }
}
