import { splitFrontmatter, stripHiddenComments } from './wikilinks'
import { detectFencedBlocks } from './codefences'

/**
 * Índiz de seiciones (l'«Outline» de Obsidian): estrae los títulos `#` a
 * `#####` de una nota — el mesmo rango que renderiza RichNote — con un slug
 * pa que les chips de la barra puedan llsvar la vista previa al título
 * correspondiente. Respeta los bloques de código (`` y ~~~) y los
 * comentarios escondidos %% como no Obsidian: lo que está dientro nun xera seiciones.
 */
export type OutlineEntry = { level: number; text: string; slug: string }

// ensin corchetes: literales direutes, como la del título en RichNote
const HEADING_LINE = /^(#{1,5})\s+(.+)$/
// El slug contiene les lletras y díxitos de cualquier alfabeto (\p{L}\p{N},
// como nes otres patrones de la casa) amás de «_»; los espacios faen «-».
const SLUG_KEEP = new RegExp('^[\\p{L}\\p{N}_]$', 'u')

export function headingSlug(text: string): string {
  const collapsed = String(text ?? '').trim().replace(/^#+\s+/, '').trim().split(/\s+/).join(' ')
  const out: string[] = []
  for (const ch of collapsed.toLowerCase()) {
    if (ch === ' ') out.push('-')
    else if (SLUG_KEEP.test(ch)) out.push(ch)
  }
  return out.join('')
}

/**
 * Slug único pa un título dientro de una mesma nota: el primer «alfa» es
 * «alfa», el segundo «alfa-1», etc. El contador vive nun Map que comparte
 * RichNote col renderizado, así que los dos llamaos cayen nel mesmo sitio.
 */
export function uniqueHeadingSlug(text: string, seen: Map<string, number>): string {
  const base = headingSlug(text) || 'seicion'
  const count = seen.get(base) ?? 0
  seen.set(base, count + 1)
  return count === 0 ? base : `${base}-${count}`
}

export function outlineFor(content: string): OutlineEntry[] {
  const body = stripHiddenComments(splitFrontmatter(String(content ?? '')).body)
  const lines = body.replace(/\r\n?/g, '\n').split('\n')
  const out: OutlineEntry[] = []
  const seen = new Map<string, number>()
  // Los cercados deteétense col mesmo analizador de la vista previa
  // (core/codefences), así que el índiz y la pantalla nunca discrepen:
  // lo que dientro de un cerrado está, solo se ve como código.
  const fenced = new Set<number>()
  for (const block of detectFencedBlocks(lines)) {
    for (let k = block.start; k < block.end; k++) fenced.add(k)
  }
  for (let index = 0; index < lines.length; index++) {
    if (fenced.has(index)) continue
    const match: RegExpExecArray | null = HEADING_LINE.exec(lines[index])
    if (!match) continue
    const text = match[2].trim().split(/\s+/).join(' ')
    if (!text) continue
    out.push({ level: match[1].length, text, slug: uniqueHeadingSlug(text, seen) })
  }
  return out
}

/**
 * Scroll spy pa el índiz (como l'«Outline» de Obsidian): dada la llista
 * ordenada de seiciones col so llinde vertical (`top`, medido contra el
 * contenedor que hace scroll) y la posición actual, diz qué sección está
 * activa: la postrera que ya pasó la llinia de la vista (+ un marxen
 * pa les cabeceres que asomen). Enantes de la primera, nada ('').
 */
export function activeOutlineSlug(entries: { slug: string; top: number }[], scrollY: number, margin = 80): string {
  let active = ''
  for (const entry of entries ?? []) {
    if (entry.top <= scrollY + margin) active = entry.slug
    else break
  }
  return active
}
