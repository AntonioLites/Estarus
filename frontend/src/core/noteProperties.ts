/**
 * Propiedaes del frontmatter al estilo del «Properties view» de Obsidian:
 * un panel de chips enantes del testo de la nota con los campos YAML
 * senciellos (`clave: valor` y `clave: [a, b]`). Es puro y nun toca
 * React: al mirare, la vista lu pinta como lu ve el usuario.
 *
 * Llínimes de la casa:
 * - solo YAML plano: les llinies indentaes (anidamiento) skipense, y
 *   también el «clave:» que les abre (nun es propiedad, es la entrada al bloque);
 * - `# comentario` y llinies balieres nun cuenten;
 * - claves duplicaes: la primera manda (nun se pinta la segunda);
 * - comines ente llaves: `["x"]` y `['x']` desencuentran.
 */
export type NoteProperty = { key: string; value: string; list: string[] }

// ensin corchetes llibres nel lliteral: fáense con new RegExp, como WIKI_RE
const LIST_RE = new RegExp('^\\[([\\s\\S]*)\\]$')
const QUOTE_RE = new RegExp('^(?:\"([^\"]*)\"|\x27([^\x27]*)\x27)$')

function unquote(text: string): string {
  const match: RegExpExecArray | null = QUOTE_RE.exec(text)
  if (!match) return text
  return match[1] ?? match[2] ?? ''
}

// «clave:» ensin valor nun es chip si lo que vien de él (saltando
// comentarios y baleros) está indentau: es la apertura de un bloque anidau,
// no una propiedad baliera como «estado:» enantes del zarro «---».
function opensNestedBlock(lines: string[], index: number): boolean {
  for (let j = index + 1; j < lines.length; j++) {
    const next = lines[j]
    const trimmed = next.trim()
    if (!trimmed || trimmed.startsWith('#')) continue
    return trimmed !== '---' && (next.startsWith(' ') || next.startsWith('\t'))
  }
  return false
}

/**
 * Estrae les propiedaes del bloque de cabecera (`front` de
 * splitFrontmatter, delimitadores `---` incluyíos). Les llinies de
 * fola del bloque, ensin entremeses: devuélvese [] si nun hay apertura.
 */
export function parseNoteProperties(front: string): NoteProperty[] {
  const source = String(front ?? '').replace(/\r\n?/g, '\n')
  const lines = source.split('\n')
  const out: NoteProperty[] = []
  const seen = new Set<string>()
  let inside = false
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]
    const trimmed = line.trim()
    if (trimmed === '---') {
      if (!inside) { inside = true; continue }
      break
    }
    if (!inside) continue
    if (!trimmed || trimmed.startsWith('#')) continue
    // YAML anidau: too lo que lleva sangría nun es soporte plano.
    if (line.startsWith(' ') || line.startsWith('\t')) continue
    const colon = trimmed.indexOf(':')
    if (colon <= 0) continue
    const key = trimmed.slice(0, colon).trim()
    if (!key || seen.has(key)) continue
    const rawValue = trimmed.slice(colon + 1).trim()
    if (!rawValue && opensNestedBlock(lines, i)) continue
    let list: string[] = []
    let value: string
    const brackets: RegExpExecArray | null = LIST_RE.exec(rawValue)
    if (brackets) {
      for (const piece of brackets[1].split(',')) {
        const item = unquote(piece.trim())
        if (item) list.push(item)
      }
      value = list.join(', ')
    } else {
      value = unquote(rawValue)
      if (value) list = [value]
    }
    seen.add(key)
    out.push({ key, value, list })
  }
  return out
}
