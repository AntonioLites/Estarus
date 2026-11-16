/**
 * Viñetes al estilo de Obsidian: `- x`, `* x`, `+ x` y numberaes `1. x`,
 * col sangrado inicial contado como nivel de anidamiento (mesmo idiomo que
 * les xeres, core/tasks: la xera compruébase ENANTES, que también parsea
 * como viñeta y hay que da-y prioridad).
 */
export type BulletLine = { marker: string; text: string; indent: number }

// Fecha con new RegExp pola fonte con clase de carácteres corchetada
// (regla de la casa col escáner de literales de esbuild).
const BULLET_RE = new RegExp('^(\\s*)([-*+]|\\d+\\.)\\s+(.+)$')

/** Diz si la llinia es una viñeta o un elemento numerado; null si no. */
export function parseBulletLine(line: string): BulletLine | null {
  const match: RegExpExecArray | null = BULLET_RE.exec(String(line ?? ''))
  if (!match) return null
  const text = match[3].trim().split(/\s+/).join(' ')
  // «-   » (marcador ensin testo detras) nun es una viñeta, sino ruido.
  if (!text) return null
  return { marker: match[2], text, indent: match[1].length }
}
