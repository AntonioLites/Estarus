/** searchFilters — los operadores de la caxa de busca, al estilo de los
 * operadores de Obsidian pero na llingua de la casa: `tag:valor` y
 * `carpeta:valor` (el alias `folder:` también vale). Too lo que nun seya
 * operador va a la busca de testo de todo vida. La lógica de partir y
 * comparar vive a parte de la vista, pa poder probala ensin render. */

export type SearchOps = {
  /** Lo que queda de busca llibre (ensin los operadores). */
  text: string
  /** Etiqueta que ha de tener la nota (comparece en minúsculas). */
  tag: string
  /** Etiqueta que nun ha de tener. */
  notTag: string
  /** Carpeta (o subcarpeta) onde vi la nota. */
  folder: string
  /** Carpeta onde nun la quiero ver. */
  notFolder: string
}

/** ¿Casa la etiqueta `tag` cola condición `want`? Igualdá total o de
 * raíz: `ia` casa con `ia` y con `ia/sub`, pero no con `ians`. */
export function tagMatch(tag: string, want: string): boolean {
  const t = String(tag ?? '').trim().toLowerCase()
  const w = String(want ?? '').trim().toLowerCase()
  if (!w) return true
  return t === w || t.startsWith(`${w}/`)
}

/** ¿Casa la carpeta `folder` cola condición `want`? La raíz («.» o los
 * nomes `raíz`/`raiz`) y el vacío son la mesma casa. Una condición casa
 * cola carpeta exacta o con cualesquier subcarpeta debaxo de ella. */
export function folderMatch(folder: string, want: string): boolean {
  const f = String(folder ?? '').trim().toLowerCase()
  const w = String(want ?? '').trim().toLowerCase()
  if (!w) return true
  if (w === '.' || w === 'raíz' || w === 'raiz') return f === '.' || f === ''
  return f === w || f.startsWith(`${w}/`)
}

// Estrema_simple: departir por espacios. Los valores nun puen tener
// espacios (documentado va); lo que nun seya operador xunase con espacios
// na busca de testo.
export function parseSearchOperators(query: string): SearchOps {
  const ops: SearchOps = { text: '', tag: '', notTag: '', folder: '', notFolder: '' }
  const textParts: string[] = []
  for (const token of String(query ?? '').split(/\s+/)) {
    if (!token) continue
    const low = token.toLowerCase()
    const negative = low.startsWith('-')
    const body = negative ? low.slice(1) : low
    let key: 'tag' | 'notTag' | 'folder' | 'notFolder' | null = null
    let valueStart = 0
    if (body.startsWith('tag:')) { key = negative ? 'notTag' : 'tag'; valueStart = 4 }
    else if (body.startsWith('folder:')) { key = negative ? 'notFolder' : 'folder'; valueStart = 7 }
    else if (body.startsWith('carpeta:')) { key = negative ? 'notFolder' : 'folder'; valueStart = 8 }
    if (!key) { textParts.push(token); continue }
    const value = token.slice(negative ? valueStart + 1 : valueStart).trim()
    if (!value) { textParts.push(token); continue }
    if (!ops[key]) ops[key] = value
    else textParts.push(token) // el segundo valor del mesmo operador vuelve a testo
  }
  ops.text = textParts.join(' ').trim()
  return ops
}
