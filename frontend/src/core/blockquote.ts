/**
 * Cites en bloque (`> testo`) al estilo de Obsidian: los `>` iniciales
 * formen la profundidad del citato (anidamiento `> >`) y el resto es el
 * testo del citato, que sigue passando per `renderInline` na vista.
 */
export type BlockquoteLine = { depth: number; content: string }

// Les fontes con corchetes/parentesis de grupo fáense con new RegExp
// (regla de la casa col escáner de literales de esbuild).
const QUOTE_RE = new RegExp('^(\\s*)((?:>\\s?)+)(.*)$')
const MARK_RE = new RegExp('>', 'g')

/**
 * Diz si la llinia es un citato en bloque. El espaciado enantes del
 * primer `>` está permitido; cada `>` (con un espacio opcional tres)
 * suma profundidad. Les llinies que nun arrancin por `>` devuelven null,
 * y un `>` suelo es un citato vacio (depth 1, content '').
 */
export function parseBlockquote(line: string): BlockquoteLine | null {
  const match: RegExpExecArray | null = QUOTE_RE.exec(String(line ?? ''))
  if (!match) return null
  const markers = match[2]
  let depth = 0
  MARK_RE.lastIndex = 0
  while (MARK_RE.exec(markers) !== null) depth++
  return { depth, content: match[3].trim() }
}
