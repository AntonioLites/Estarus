/**
 * Bloques de código cercaos con ```` ``` o `~~~`, al estilo Obsidian:
 * la llinia qu'abre lleva el nome del llinguaxe opcional (se amuesa
 * como distintivo na esquina) y el resto cal testo lliteral — ensin
 * formato inline ni enllaces, que es lo que tien un bloqueo de código.
 *
 * Regles de la casa (simplificaciones de CommonMark anotaes bene):
 * - el cerrado ha de ser del mesmo carácter (`` ` `` o `~`), col mesmo
 *   llargo o más, y ensin testo dendepoés;
 * - una llinia con info (`` ```js ``) dientro del bloque no zierra:
 *   cal contenío;
 * - un bloque ensin cerrar estira hasta el final de la nota, como hace
 *  'l editor de Obsidian cuando queda a medá.
 */
export type CodeFence = { lang: string; lines: string[]; start: number; end: number }

// Les fontes con corchetes/llaves de grupo fáense con new RegExp
// (regla de la casa col escáner de literales de esbuild).
const FENCE_MARK = new RegExp('^(\\s*)(`{3,}|~{3,})(.*)$')

/** Estrema bloques de código. `end` es esclusivo, como no otras detecciones. */
export function detectFencedBlocks(lines: string[]): CodeFence[] {
  const blocks: CodeFence[] = []
  let index = 0
  while (index < lines.length) {
    const open = FENCE_MARK.exec(String(lines[index] ?? ''))
    if (!open) { index++; continue }
    const marker = open[2]
    const info = open[3].trim()
    // el info-string nun puede contener el caláter de la cerca (CommonMark).
    if (info.includes(marker[0])) { index++; continue }
    const lang = info ? info.split(/\s+/)[0] : ''
    const body: string[] = []
    let probe = index + 1
    let closed = false
    while (probe < lines.length) {
      const cand = FENCE_MARK.exec(String(lines[probe] ?? ''))
      const pureClose = cand !== null && cand[2][0] === marker[0] && cand[2].length >= marker.length && cand[3].trim() === ''
      if (pureClose) { closed = true; probe++; break }
      body.push(String(lines[probe] ?? ''))
      probe++
    }
    blocks.push({ lang, lines: body, start: index, end: closed ? probe : lines.length })
    index = closed ? probe : lines.length
  }
  return blocks
}

/**
 * Testo xunto de un bloqueo de código: les llinies xuntes con \n, ensin
 * adornos. Es LA única fonte del testo que se ve na pantalla (`<code>`)
 * y del que va al portapapeles col botón «Copiar» — así la copia
 * nunca discrepa de lo que el usuario vio.
 */
export function codeCopyText(lines: string[]): string {
  return (lines ?? []).join('\n')
}
