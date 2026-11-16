import { fuzzyRank, fuzzyScore } from './fuzzy'

/** Que está pidiendo el teclao: un enlace `[[` o una etiqueta `#`. */
export type SuggestKind = 'link' | 'tag'

export type WikiSuggestState = {
  kind?: SuggestKind
  /** Lo que se llea escrito dentro del `[[` (o del `#`) todavía abierto. */
  query: string
  /** Candidatas por ordén difuso, ya recortadas al limite. */
  items: { title: string }[]
  /** Posición del `[[` (o del `#`) abierto: aqui empieza la sustitución al elegir. */
  from: number
}

/** Candidato del autocompletado: un título pelau o un par título+aliases
 * (las «aliases» del frontmatter de Obsidian también abren la nota). */
export type WikiCandidate = string | { title: string; aliases?: string[] }

type CandidateEntry = { title: string; names: string[] }

function toCandidateEntry(c: WikiCandidate): CandidateEntry | null {
  if (typeof c === 'string') {
    const title = c.trim()
    return title ? { title, names: [title] } : null
  }
  const title = String(c?.title ?? '').trim()
  if (!title) return null
  const names = [title, ...(c.aliases ?? [])].map((name) => name.trim()).filter((name) => name.length > 0)
  return { title, names: Array.from(new Set(names)) }
}

/**
 * Autocompletado de wikilinks al estilo Obsidian: si justo antes del cursor
 * hay un `[[` abierto (sin `]]` ni salto de linea en medio), esto devuelvía
 * la consulta y las notas candidatas. Con nada abierto, null.
 * El punto se hace contra tódolos los nomes (título + aliases), pero lo que
 * es ofrez y es insera es siempre el título de la nota.
 */
export function suggestWikiInsert(value: string, caret: number, titles: WikiCandidate[], limit = 8): WikiSuggestState | null {
  const safeCaret = Math.max(0, Math.min(caret, value.length))
  const before = value.slice(0, safeCaret)
  const open = before.lastIndexOf('[[')
  if (open < 0) return null
  const between = before.slice(open + 2)
  // Un salto de linea o un cierre ya visto: ese corchete es texto, no una llamada.
  if (between.includes('\n') || between.includes(']]')) return null
  const entries = titles.map(toCandidateEntry).filter((entry): entry is CandidateEntry => entry !== null)
  let ranked = entries
  if (between.trim()) {
    ranked = entries
      .map((entry, index) => ({ entry, index, score: Math.max(...entry.names.map((name) => fuzzyScore(between, name))) }))
      .filter((scored) => scored.score >= 0)
      .sort((a, b) => b.score - a.score || a.index - b.index)
      .map((scored) => scored.entry)
  }
  const items = ranked.slice(0, limit).map((entry) => ({ title: entry.title }))
  if (!items.length) return null
  return { kind: 'link', query: between, items, from: open }
}

// Una almohadilla que abre etiqueta: al arranque de linia o tras espacio,
// y lo que llea detras son letras, números, _, - o / (lo de Obsidian).
// Exijen el anclaje con $, así solo cuenta si el cursor está justo detrás
// de la parte escribía — «párrafo#ancla» o «1#2» nunca llaman a la lista.
const TAG_OPEN = new RegExp('(?:^|(?<=[\\s*]))#(\\p{L}[\\p{L}\\p{N}_/-]*)?$','u')

/**
 * Autocompletado de etiquetas al estilo Obsidian: si el cursor está detrás
 * de una `#` recién abría (arranque de linia o tras espacio), devuelvía la
 * consulta y las etiquetas conoidas candidatas. Con nada abierto, null.
 */
export function suggestTagInsert(value: string, caret: number, knownTags: string[], limit = 8): WikiSuggestState | null {
  const safeCaret = Math.max(0, Math.min(caret, value.length))
  const before = value.slice(0, safeCaret)
  const match = TAG_OPEN.exec(before)
  if (!match) return null
  const query = match[1] ?? ''
  const clean = knownTags.map((tag) => tag.replace(/^#+/, '').trim()).filter((tag) => tag.length > 0)
  const deduped = Array.from(new Set(clean))
  const ranked = query.trim() ? fuzzyRank(query, deduped, (tag) => tag) : deduped
  const items = ranked.slice(0, limit).map((tag) => ({ title: tag }))
  if (!items.length) return null
  return { kind: 'tag', query, items, from: safeCaret - query.length - 1 }
}

/**
 * Inserta la etiqueta elegida: sustituye la `#consulta` del cursor por la
 * `#etiqueta` completa y deja el cursor justó detrás, listo para seguir.
 */
export function applyTagInsert(value: string, caret: number, from: number, tag: string): { value: string; caret: number } {
  const safeCaret = Math.max(from, Math.min(caret, value.length))
  const before = value.slice(0, from)
  const after = value.slice(safeCaret)
  const insert = `#${tag.replace(/^#+/, '')}`
  return { value: `${before}${insert}${after}`, caret: before.length + insert.length }
}

/**
 * Inserta el título elegido: sustituye el `[[consulta` del cursor por el
 * `[[título]]` completo y deja el cursor justo detrás, listo para seguir.
 */
export function applyWikiInsert(value: string, caret: number, from: number, title: string): { value: string; caret: number } {
  const safeCaret = Math.max(from, Math.min(caret, value.length))
  const before = value.slice(0, from)
  const after = value.slice(safeCaret)
  const insert = `[[${title}]]`
  return { value: `${before}${insert}${after}`, caret: before.length + insert.length }
}

/**
 * Inserta un trozo de testo na posición del cursor (o pinta la seleición
 * escoyida) y deja el cursor xusto detrás, preparo pa siguir — la mañana
 * «Insert current date» de les plantíes de Obsidian, col lógica sola y
 * a parte de la pintura. Les posiciones torcíense a les llende: si salen
 * fuera del testo, o de revies, recórtense, y la selición invierte nun
 * se muerde xamas.
 */
export function insertAtCaret(value: string, start: number, end: number, chunk: string): { value: string; caret: number } {
  const safeStart = Math.max(0, Math.min(Number.isFinite(start) ? start : 0, value.length))
  const safeEnd = Math.max(safeStart, Math.min(Number.isFinite(end) ? end : safeStart, value.length))
  const before = value.slice(0, safeStart)
  const after = value.slice(safeEnd)
  return { value: `${before}${chunk}${after}`, caret: before.length + chunk.length }
}
