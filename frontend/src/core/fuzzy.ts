/**
 * Búsqueda difusa al estilo fzf/Obsidian (quick switcher): subsecuencia de
 * caracteres con bonos por arranque de texto, frontera de palabra y racha
 * continua. -1 = no casa; 0 = consulta vacía (todo vale). Probada en
 * fuzzy.test.ts — la misma escala que demostró el arnés de obsidian-lite.
 */

export function fuzzyScore(query: string, text: string): number {
  const q = (query || '').toLowerCase()
  const t = String(text ?? '')
  const tl = t.toLowerCase()
  if (!q) return 0
  if (q.length > tl.length) return -1
  if (tl === q) return 1000
  let score = 0
  let ti = 0
  let streak = 0
  for (let qi = 0; qi < q.length; qi++) {
    const c = q[qi]
    if (c === ' ') continue
    let found = -1
    for (let k = ti; k < tl.length; k++) {
      if (tl[k] === c) { found = k; break }
    }
    if (found === -1) return -1
    score += 1
    if (found === ti) {
      streak++
      score += 2 * streak
    } else {
      if (found === 0) score += 8
      else if (/[\s\/_\-.]/.test(tl[found - 1])) score += 5
      streak = 0
    }
    ti = found + 1
  }
  const qLen = q.replace(/\s/g, '').length
  score -= (ti - qLen) * 0.5
  score -= (qLen / Math.max(1, tl.length)) * 3
  return Math.max(0.1, score)
}

/** Ordena estable por puntuación difusa; con consulta vacía devuelve el orden original. */
export function fuzzyRank<T>(query: string, items: T[], text: (item: T) => string): T[] {
  if (!query.trim()) return items.slice()
  const scored = items
    .map((item, index) => ({ item, index, score: fuzzyScore(query, text(item)) }))
    .filter((entry) => entry.score >= 0)
  scored.sort((a, b) => b.score - a.score || a.index - b.index)
  return scored.map((entry) => entry.item)
}
