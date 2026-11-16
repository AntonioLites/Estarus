/**
 * Lógica de wiki-links para la Biblioteca, probada en wikilinks.test.ts.
 * Mismas reglas que demostró el arnés de obsidian-lite: normalización en
 * minúsculas sin «.md», resolución tolerante con carpetas y detección de
 * enlaces fantasma (los que apuntan a una nota que aún no existe).
 */

export type WikiNodeLike = { id: string; title: string; preview?: string; folder?: string; path?: string; aliases?: string[] }

// Construido con new RegExp: el literal con doble escape de corchetes vuelve
// locos al escáner de regex de esbuild (cierra clases a destiempo).
const WIKI_RE = new RegExp('\\[\\[([^\\[\\]|#]+)(?:#[^\\[\\]|]*)?(?:\\|[^\\]]*)?\\]\\]', 'g')

/** Minúsculas, recortada y sin sufijo «.md». */
export function normalizeNoteTitle(value: string): string {
  return String(value ?? '').trim().toLowerCase().replace(/\.md$/i, '')
}

/** Duplica nombres en minúsculas para crear desde un enlace fantasma. */
export function titleFromGhost(normalized: string): string {
  return normalized.replace(/(^|[\s\/_-])(\p{L})/gu, (_all, sep: string, letter: string) => sep + letter.toUpperCase())
}

/**
 * El enllaz «copiable» de una nota, tal que lu copia Obsidian al portapapeles:
 * `[[Título]]` col título canónico recortado. Si el título viniera vacio,
 * devolvemos la cadena vacía pa que la vista nun copie basura.
 */
export function wikiLinkFor(node: { title: string }): string {
  const title = String(node?.title ?? '').trim()
  return title ? `[[${title}]]` : ''
}

/** el orde que puede llellar la llista de la Biblioteca. */
export type KnowledgeSortMode = 'title' | 'modified'

/**
 * el orde de la llista al estilo de la esploradora de archivos de Obsidian:
 * alfabético de título (ensin estremales) o, si se peta, de la cabera
 * modificación (lo más nuevo alantre), desfaciendo empates col título pa
 * que la llista nunca brinque de baldes. Devuelve un array nuevo:
 * el orixinal queda com lu está.
 */
export function sortKnowledgeNodes<T extends { title: string; modified?: string }>(nodes: T[], mode: KnowledgeSortMode): T[] {
  const list = (nodes ?? []).slice()
  const byTitle = (a: T, b: T) => String(a?.title ?? '').toLowerCase().localeCompare(String(b?.title ?? '').toLowerCase())
  if (mode === 'modified') {
    return list.sort((a, b) => {
      const left = String(a?.modified ?? '')
      const right = String(b?.modified ?? '')
      if (left !== right) return left < right ? 1 : -1
      return byTitle(a, b)
    })
  }
  return list.sort(byTitle)
}

// Constroío con new RegExp (mesma razón que WIKI_RE: el escáner de esbuild).
// Caracteres prohibidos en nomes de archivo pa Windows — también los de control.
const FORBIDDEN_NAME_RE = new RegExp('[\\\\/:*?"<>|\\x00-\\x1f]')
const RESERVED_NAMES = new Set(['con', 'prn', 'aux', 'nul', 'com1', 'com2', 'com3', 'com4', 'com5', 'com6', 'com7', 'com8', 'com9', 'lpt1', 'lpt2', 'lpt3', 'lpt4', 'lpt5', 'lpt6', 'lpt7', 'lpt8', 'lpt9'])

/**
 * Por qué esti nome de nota nun vale, al estilo de Obsidian (que respeta
 * les torgales de Windows): devuelve la cadena vacía si lu es bon, y si
 * no una frase para el toast — ya está escrita pa que la vea la xente.
 */
export function invalidNoteNameReason(name: string): string {
  const raw = String(name ?? '')
  if (!raw.trim()) return "El nome ha de tener dalgo."
  if (FORBIDDEN_NAME_RE.test(raw)) return 'El nome nun pue llevar \\ / : * ? " < > | ni caracteres de control.'
  if (/[.]$/.test(raw) || /\s$/.test(raw)) return "El nome nun pue acabar en punto ni no espacio."
  // Windows reserva CON, PRN... también con extensión (con.txt val lo mismo).
  if (RESERVED_NAMES.has(raw.trim().toLowerCase().split('.')[0] ?? '')) return `«${raw.trim()}» es reserváo por Windows; escueyi otro nome.`
  return ''
}

/** Una carpeta de la bóveda resumida: cuántos notes y la cabera actualización. */
export type FolderStat = { folder: string; count: number; newest: string }

/**
 * Resumen de carpetes pa la ral de la izquierda, al estilo de la esploradora
 * de archivos de Obsidian: notes que vive en cada carpeta y la marca de tiempo
 * más nuevo de ente elles. Les notes ensin carpeta (la raíz) nun cuenten —
 * el llateral amuesa solo lo que vive en subcarpetes. Va de más notes a
 * menos, y a igual volume, alfabético, pa que la ral nun cambote de baldes.
 */
export function folderStats(nodes: { folder?: string; modified?: string }[]): FolderStat[] {
  const map = new Map<string, FolderStat>()
  for (const node of nodes ?? []) {
    const folder = String(node?.folder ?? '').trim()
    if (!folder) continue
    const modified = String(node?.modified ?? '')
    const current = map.get(folder)
    if (!current) map.set(folder, { folder, count: 1, newest: modified })
    else {
      current.count += 1
      if (modified > current.newest) current.newest = modified
    }
  }
  return Array.from(map.values()).sort((a, b) => b.count - a.count || a.folder.localeCompare(b.folder))
}

/**
 * La busca y el quick switcher han de topar la nota también cuando se la
 * mente por una de les sos ALIAS: «Mercurio» pue val pa topar «Hermes».
 * Compara en minúsculas, por contención; la consulta vacía val pa too.
 */
export function matchesAnyName(node: { title: string; aliases?: string[] }, query: string): boolean {
  const q = String(query ?? '').trim().toLowerCase()
  if (!q) return true
  if (node.title.toLowerCase().includes(q)) return true
  return (node.aliases ?? []).some((alias) => alias.toLowerCase().includes(q))
}

/**
 * Panel de etiquetes al estilo Obsidian: recuenta qué etiqueta tien cada
 * nota de la bóveda. Van después les más usaes (y, a igual, alfabéticamente),
 * que es el orde en que es amuesen nel llateral.
 */
export function tagCounts(nodes: { tags?: string[] }[]): { tag: string; count: number }[] {
  const counts = new Map<string, number>()
  for (const node of nodes ?? []) {
    for (const tag of node.tags ?? []) {
      const clean = String(tag ?? '').trim()
      if (!clean) continue
      counts.set(clean, (counts.get(clean) || 0) + 1)
    }
  }
  return Array.from(counts.entries())
    .map(([tag, count]) => ({ tag, count }))
    .sort((a, b) => b.count - a.count || a.tag.localeCompare(b.tag))
}

/**
 * Próssimo valor de la caxa de busca al pinchar una etiqueta (Obsidian):
 * si ya taba filtrando solo por esa etiqueta, quítase el filtre; sino,
 * ponse. Así les pílulas de la nota y el llateral comparten el mesmo
 * comportamiento de "clic pa activar, clic pa desactivar".
 */
export function nextTagSearch(current: string, tag: string): string {
  const clean = String(tag ?? '').trim().toLowerCase()
  if (!clean) return current
  return current.trim().toLowerCase() === clean ? '' : clean
}

/** Enlaces wiki del texto, sin duplicar (guarda el orden de aparición). */
export function parseWikiLinks(text: string): { raw: string; display: string }[] {
  const out: { raw: string; display: string }[] = []
  const seen = new Set<string>()
  const source = String(text ?? '')
  WIKI_RE.lastIndex = 0
  let match: RegExpExecArray | null
  while ((match = WIKI_RE.exec(source)) !== null) {
    const raw = match[1].trim()
    if (!raw) continue
    const key = normalizeNoteTitle(raw)
    if (seen.has(key)) continue
    seen.add(key)
    // El alias («[[destino|alias]]») es lo que se lee en pantalla.
    const aliasStart = match[0].lastIndexOf('|')
    const display = aliasStart >= 0 && aliasStart < match[0].length - 2
      ? match[0].slice(aliasStart + 1, -2).trim() || raw
      : raw
    out.push({ raw, display })
  }
  return out
}

/** Resuelve un destino wiki contra los nodos: título exacto, base de la ruta
 * o alias del frontmatter (neste último caso, el título siempre manda, como
 * nel backend). */
export function resolveWikiTarget<T extends WikiNodeLike>(nodes: T[], raw: string): T | undefined {
  const key = normalizeNoteTitle(raw)
  const base = key.split('/').pop() || key
  return nodes.find((node) => normalizeNoteTitle(node.title) === key)
    || nodes.find((node) => normalizeNoteTitle(node.title) === base)
    || nodes.find((node) => (node.aliases ?? []).some((alias) => normalizeNoteTitle(alias) === key))
    || nodes.find((node) => (node.aliases ?? []).some((alias) => normalizeNoteTitle(alias) === base))
}

/** Quita el bloque YAML de cabecera para la vista previa (Obsidian lo oculta). */
export function splitFrontmatter(content: string): { front: string; body: string } {
  const source = String(content ?? '').replace(/\r\n?/g, '\n')
  if (!source.startsWith('---\n')) return { front: '', body: source }
  // El zarrado ha de ser una llinia «---» entera (con espacios val): una
  // llinia que solo EMPENZIA con «---» es cuerpo, no delimitador, como
  // hace Obsidian col YAML. Encontrase primero, el vieyo indexOf cegaba.
  const lines = source.split('\n')
  let offset = 4
  for (let i = 1; i < lines.length; i++) {
    if (lines[i].trim() === '---') {
      const cut = Math.min(offset + lines[i].length + 1, source.length)
      return { front: source.slice(0, cut), body: source.slice(cut) }
    }
    offset += lines[i].length + 1
  }
  return { front: '', body: source }
}

// «%%comentarios escondidos%%» de Obsidian: nun se amuesen na vista previa.
// Fechu con new RegExp (mesma razón que WIKI_RE: el escáner de esbuild).
// Los %% que queden ensin parexa dexen-se tal cual, como fa el aplicación
// orixinal — solo los bloques pareyaos desapaecen.
const HIDDEN_RE = new RegExp('%%[\\s\\S]*?%%', 'g')

/** Desanicia los comentarios escondidos pareyaos del testo de la vista. */
export function stripHiddenComments(text: string): string {
  const source = String(text ?? '')
  HIDDEN_RE.lastIndex = 0
  return source.replace(HIDDEN_RE, '')
}

/**
 * Métricas al estilo de la barra de estado de Obsidian: cuántos pallabres y
 * cuántos calacteres tien el cuerpo. El frontmatter y los comentarios
 * escondidos nun cuenten — lo que naide ve, naide lo cuenta. Una pallabra
 * es un intre ensin espadrios que lleva al menos una lletra o un númbero
 * (la puntuación sola solo es puntuación).
 */
export function noteMetrics(content: string): { words: number; chars: number; minutes: number } {
  const body = stripHiddenComments(splitFrontmatter(content).body).replace(/\r\n?/g, '\n').trim()
  if (!body) return { words: 0, chars: 0, minutes: 0 }
  const hasWordChar = new RegExp('\\p{L}|\\p{N}', 'u')
  const words = body.split(/\s+/).filter((token) => hasWordChar.test(token)).length
  // Ritmo de llectura simplificáo: 200 pallabres per minute y siempre
  // al menos un minuto si hay da qué que lleer, como na barra del orixinal.
  const minutes = words === 0 ? 0 : Math.max(1, Math.ceil(words / 200))
  return { words, chars: Array.from(body).length, minutes }
}

/** Vecinos direcionados de un nodo en el grafo: quién le apunta y a quién apunta. */
export function linkNeighbours(edges: { source: string; target: string }[], id: string): { incoming: string[]; outgoing: string[] } {
  const incoming: string[] = []
  const outgoing: string[] = []
  for (const edge of edges) {
    if (edge.target === id && edge.source !== id && !incoming.includes(edge.source)) incoming.push(edge.source)
    if (edge.source === id && edge.target !== id && !outgoing.includes(edge.target)) outgoing.push(edge.target)
  }
  return { incoming, outgoing }
}

/**
 * Les notes «orfes» al estilo Obsidian: les que nun tienen ni un enllaz
 * saliente ni uno entrante (enllazase a sí mesma tampoco hace compañía,
 * igual que en `linkNeighbours`). Devuelve los ID pa que la ral les cunte
 * y la llista les puea amosar sola.
 */
export function orphanIDs(nodes: { id: string }[], edges: { source: string; target: string }[]): string[] {
  const linked = new Set<string>()
  for (const edge of edges) {
    if (edge.source === edge.target) continue
    linked.add(edge.source)
    linked.add(edge.target)
  }
  return nodes.filter((node) => !linked.has(node.id)).map((node) => node.id)
}

/** Destinos wiki del cuerpo que aún no tienen nota (los «fantasmas» del árbol). */
export function ghostTargets<T extends WikiNodeLike>(content: string, nodes: T[]): string[] {
  const out: string[] = []
  for (const link of parseWikiLinks(content)) {
    const key = normalizeNoteTitle(link.raw)
    if (!resolveWikiTarget(nodes, link.raw) && !out.includes(key)) out.push(key)
  }
  return out
}

/**
 * Menciones sin enlazar: nodos cuyo texto (vista previa) nombra al título
 * elegido sin tener un enlace ya en either dirección — la chispa para
 * cerrar conexiones que el autor dejó sueltas.
 */
export function unlinkedMentions<T extends WikiNodeLike>(
  nodes: T[],
  selected: { id: string; title: string },
  edges: { source: string; target: string }[],
): T[] {
  const needle = normalizeNoteTitle(selected.title)
  if (needle.length < 3) return []
  const linked = new Set<string>()
  for (const edge of edges) {
    if (edge.source === selected.id) linked.add(edge.target)
    if (edge.target === selected.id) linked.add(edge.source)
  }
  return nodes.filter((node) => {
    if (node.id === selected.id || linked.has(node.id)) return false
    const hay = `${node.title} ${node.preview || ''}`.toLowerCase()
    return hay.includes(needle)
  })
}

/**
 * Menciones sin enlazar para el panel: si el backend ya trayo el escaneu
 * entero de los cuerpos (graph.mentions), úsase él — filtra por destíno,
 * descarta los que ya teníen enlace en cualaquier dirección y quita
 * duplicaos, calquiendo el orde del backend. Si no (backend vieyo o
 * respuesta parcial), cae de vuelta al escaneu somero de previews.
 */
export function mentionNodesFor<T extends WikiNodeLike>(
  nodes: T[],
  selected: { id: string; title: string },
  edges: { source: string; target: string }[],
  mentions: { source: string; target: string }[] | undefined,
  incoming: string[],
  outgoing: string[],
): T[] {
  if (!mentions) return unlinkedMentions(nodes, selected, edges)
  const linked = new Set<string>([...incoming, ...outgoing])
  const picked: T[] = []
  const seen = new Set<string>()
  for (const mention of mentions) {
    if (mention.target !== selected.id || seen.has(mention.source) || linked.has(mention.source)) continue
    const node = nodes.find((candidate) => candidate.id === mention.source)
    if (node) {
      picked.push(node)
      seen.add(mention.source)
    }
  }
  return picked
}

// Contra la transclusion ![[Nota]] de Obsidian: solo cuenta la línea entera,
// con el `!` pegado al doble corchete. Admite alias y ancla (se ignoran al
// embutir: lo que importa es el destino).
const EMBED_LINE = new RegExp('^\\s*!\\[\\[([^\\[\\]|#]+)(?:#[^\\[\\]|]*)?(?:\\|[^\\]]*)?\\]\\]\\s*$')

/** Devuelve el destino del embebido si la línea es UN `![[Nota]]` suelto; null si no. */
export function matchEmbedLine(line: string): string | null {
  const source = String(line ?? '')
  EMBED_LINE.lastIndex = 0
  const match = EMBED_LINE.exec(source)
  if (!match) return null
  const raw = match[1].trim()
  return raw || null
}

/** Ruta normalizada pa copiar al portapapeles al estilo «Copy file path»
 * de Obsidian: relativa a la bóveda, siempre con barras, ensin segmentos
 * vanos, barras dobles ni puntos de ruta (`.`). Si nun hay ruta, devuelve
 * cadena baliera. Sin regex: les doble barras resuelvense partiendo y
 * botando los piecezos vacíos o de salto. */
export function clipboardPathFor(node: { path?: string; title?: string }): string {
  const raw = String(node?.path ?? '').trim()
  if (!raw) return ''
  const parts: string[] = []
  for (const piece of raw.split('\\').join('/').split('/')) {
    const part = piece.trim()
    if (!part || part === '.') continue
    parts.push(part)
  }
  return parts.join('/')
}

/** Enllaz a sección pa copiar al portapapeles al estilo «Copy link to
 * heading» de Obsidian: `[[Título#Sección]]`. La sección normalízase:
 * quítense los `#` del anicio, recórtense los estremos y xúntense los
 * espacios de más. Título balien → cadena baliera (nun hay qué copiar);
 * sección baliera → el `[[Título]]` de todo vida. */
export function headingLinkFor(node: { title?: string }, heading: string): string {
  const title = String(node?.title ?? '').trim()
  if (!title) return ''
  const raw = String(heading ?? '').trim()
  if (!raw) return `[[${title}]]`
  const cleaned = raw.replace(/^#+\s+/, '').trim().split(/\s+/).join(' ')
  if (!cleaned) return `[[${title}]]`
  return `[[${title}#${cleaned}]]`
}

/** Índiz al debalo pa la llista de notes, al estilo del complemento
 * «Random note» de Obsidian: `rand` es la fonte de azaro (inyectable pa
 * poder probala con un valor hizo). Devuelve un índiz válido [0, length)
 * o -1 si nun hay ónde esblltar. Torrones de `rand` (NaN, fora de [0,1),
 * negativos) llévense con calma: usa la parte fraccionaria del valor. */
export function pickRandomIndex(length: number, rand: () => number): number {
  const n = Number.isFinite(length) ? Math.floor(length) : 0
  if (n <= 0) return -1
  const raw = rand()
  const roll = Number.isFinite(raw) ? Math.abs(raw % 1) : 0
  return Math.min(n - 1, Math.floor(roll * n))
}
