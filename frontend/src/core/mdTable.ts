/**
 * Tables GFM (`| cabezera | cabezera |` + `| --- | --- |`) pa la vista
 * previa, como no Obsidian. Puro y ensin alineado: reconozse la separadora
 * colos `:` de rientes, pero el alliniamiento dexáo está pa otro día;
 * estráyase el cuerpo entero de la tabla.
 */
export type TableBlock = { rows: string[][]; start: number; end: number }

// celda de la llinia separadora: «---», «:---», «:-»… ensin corchetes:
// fáense con new RegExp, como WIKI_RE (el escáner de esbuild col corchetes).
const SEP_CELL = new RegExp('^\\s*:?-+:?\\s*$')

/** Estrae les celdes de una llinia de tabla; null si nun lo es. El `\|`
 * dientro de una celda es un «|» lliteral, no un separtor. */
export function tableCells(line: string): string[] | null {
  const trimmed = String(line ?? '').trim()
  if (!trimmed.includes('|')) return null
  let body = trimmed
  if (body.startsWith('|')) body = body.slice(1)
  // El pipe final escapaáo (`a \|`) forma parte de la celda, no el
  // delimitador de la fila: solo se corta'l pipe no precedío de barra.
  if (body.endsWith('|') && body.length > 0 && body[body.length - 2] !== '\\') body = body.slice(0, -1)
  const cells: string[] = []
  let current = ''
  for (let i = 0; i < body.length; i++) {
    const ch = body[i]
    if (ch === '\\' && body[i + 1] === '|') { current += '|'; i++; continue }
    if (ch === '|') { cells.push(current.trim()); current = ''; continue }
    current += ch
  }
  cells.push(current.trim())
  return cells
}

/** Diz si la llinia es la separadora (`| --- | :-: |`) que antecede a
 * una tabla GFM. Es «toos» los caracteres de la celda: espacios, «-» y «:». */
export function isTableSeparatorRow(line: string): boolean {
  const cells = tableCells(line)
  if (!cells || cells.length === 0) return false
  return cells.every((cell) => SEP_CELL.test(cell))
}

/**
 * Alcuéntra les tabloques de la llista de llinies: cabecera + separadora
 * col mesmo númbero de celdes, y después les llinies de cuerpo que
 * calcen en númbero. La primera llinia que nun encaixa zarra el bloque
 * (como el blanko, que nun es fila de tabla).
 */
export function detectTables(lines: string[]): TableBlock[] {
  const out: TableBlock[] = []
  let i = 0
  while (i < lines.length) {
    const header = tableCells(lines[i])
    const sep = i + 1 < lines.length ? tableCells(lines[i + 1]) : null
    const sepOk = Boolean(sep && header && header.length > 0 && sep.length === header.length && sep.every((cell) => SEP_CELL.test(cell)))
    if (header && header.length > 0 && sepOk) {
      const rows: string[][] = [header]
      let j = i + 2
      while (j < lines.length) {
        const row = tableCells(lines[j])
        if (!row || row.length !== header.length) break
        rows.push(row)
        j++
      }
      out.push({ rows, start: i, end: j })
      i = j
      continue
    }
    i++
  }
  return out
}
