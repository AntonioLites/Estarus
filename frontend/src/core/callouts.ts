/**
 * Callouts `> [!tipo] Titulo` al estilo de Obsidian: una cita cuya primera
 * llinia lleva `[!tipo]` conviértese en caxa destaca con cabecera e icono;
 * les llinies de cita que la siguen (fasta la primer llinia que nun es cita)
 * formen el so cuerpo, col marcado `>` quitáo una sola vegada.
 *
 * Simplificaciones de la casa: el marcador de plegado `+`/`-` de Obsidian
 * acéptase y ignórase (la vista nun plega); el tipo pon se en minúsculas
 * pa les clases CSS y el icono; un `[!x]` ensin tipo alfabético nun es
 * callout (cal cita normal).
 */
export type CalloutHeader = { kind: string; title: string }
export type CalloutBlock = { header: CalloutHeader; body: string[]; start: number; end: number }

// Les fontes con corchetes/parentesis de grupo fáense con new RegExp
// (regla de la casa col escáner de literales de esbuild).
const CALLOUT_HEADER = new RegExp('^\\s*>\\s*\\[!([A-Za-z][A-Za-z0-9_-]*)\\][+-]?\\s*(.*)$')
const QUOTE_LINE = new RegExp('^\\s*>')
const QUOTE_STRIP = new RegExp('^\\s*>\\s?(.*)$')

const ICONS: Record<string, string> = {
  note: '✎',
  info: 'ℹ',
  tip: '✦',
  warning: '⚠',
  danger: '⚠',
  question: '?',
  help: '?',
  success: '✔',
  ok: '✔',
  failure: '✖',
  fail: '✖',
  missing: '✖',
  bug: '✖',
  example: '▣',
  quote: '❝',
  cite: '❝',
}

/** Diz si la llinia es cabecera de callout y devuelve `{kind, title}`. */
export function parseCallout(line: string): CalloutHeader | null {
  const match: RegExpExecArray | null = CALLOUT_HEADER.exec(String(line ?? ''))
  if (!match) return null
  return { kind: match[1].toLowerCase(), title: match[2].trim() }
}

/** Icono pa la cabecera; los tipos desconocíos salen por un rombo xeneral. */
export function calloutIcon(kind: string): string {
  const key = String(kind ?? '').toLowerCase()
  return ICONS[key] || '◆'
}

function isQuoteLine(line: string): boolean {
  return QUOTE_LINE.test(String(line ?? ''))
}

function stripQuoteMarker(line: string): string {
  const match: RegExpExecArray | null = QUOTE_STRIP.exec(String(line ?? ''))
  return match ? match[1] : String(line ?? '')
}

/**
 * Estrema bloques de callout: la cabecera abre bloque y el cuerpo recueye
 * les llinies de cita subsiguientes (un `[!otro]` en mitad abre un bloque
 * nuevo). `end` es esclusivo, como en `detectTables`.
 */
export function detectCalloutBlocks(lines: string[]): CalloutBlock[] {
  const blocks: CalloutBlock[] = []
  let index = 0
  while (index < lines.length) {
    const header = parseCallout(lines[index])
    if (!header) { index++; continue }
    const body: string[] = []
    let probe = index + 1
    while (probe < lines.length && isQuoteLine(lines[probe]) && !parseCallout(lines[probe])) {
      body.push(stripQuoteMarker(lines[probe]))
      probe++
    }
    blocks.push({ header, body, start: index, end: probe })
    index = probe
  }
  return blocks
}
