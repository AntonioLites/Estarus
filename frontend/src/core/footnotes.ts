/**
 * Notes al pie (`[^id]`) al estilo de Obsidian: les definiciones
 * `[^id]: testo` desapaecen del fluxo de la nota y van a la cola,
 * numberaes nel orde de la primera apaición de la referencia. Les
 * definiciones ensin referenciar también apaecen, tres les usaes.
 */
export type FootnoteDef = { id: string; body: string }
export type FootnoteRef = { id: string; number: number }
export type FootnoteEntry = FootnoteDef & { number: number }

// Too les fontes con corchetes fáense con new RegExp (regla de la casa
// col escáner de literales de esbuild).
import { detectFencedBlocks } from './codefences'

const DEF_RE = new RegExp('^\\[\\^(\\S[^\\]]*)\\]:\\s*(.*)$')
const REF_RE = new RegExp('\\[\\^(\\S[^\\]]*)\\]', 'g')
// Llinia de continación: dos o más espacios espublientes y da qué testo.
const CONT_RE = new RegExp('^\\s{2,}\\S')

/**
 * Estrema les definiciones del cuerpo: les llinies `[^id]: testo` (ensin
 * sangría inicial) y les sos continuaciones indentaes salíen del cuerpo
 * y formen la nota. Too lo demás cal tal cual.
 */
export function extractFootnoteDefs(content: string): { defs: FootnoteDef[]; body: string } {
  const lines = String(content ?? '').replace(/\r\n?/g, '\n').split('\n')
  // Les definiciones dientro de un cerrado de código son lliterales: la
  // vista previa pinta el bloque tal cual, así que nun se estremen equi.
  const fenced = new Set<number>()
  for (const block of detectFencedBlocks(lines)) {
    for (let k = block.start; k < block.end; k++) fenced.add(k)
  }
  const defs: FootnoteDef[] = []
  const kept: string[] = []
  let lastDef = -1
  for (let index = 0; index < lines.length; index++) {
    const line = lines[index]
    if (fenced.has(index)) { lastDef = -1; kept.push(line); continue }
    const def: RegExpExecArray | null = DEF_RE.exec(line)
    if (def) {
      defs.push({ id: def[1], body: def[2].trim() })
      lastDef = defs.length - 1
      continue
    }
    if (lastDef >= 0 && CONT_RE.test(line)) {
      const piece = line.trim()
      if (piece) defs[lastDef].body = `${defs[lastDef].body} ${piece}`
      continue
    }
    lastDef = -1
    kept.push(line)
  }
  return { defs, body: kept.join('\n') }
}

/** Referencies usaes nel cuerpo: ids con definición, ensin repitir, nel
 * orde de la primera apaición. Los ids ensin definición cálnquen fuera
 * (la vista los pinta como testo lliteral, como no Obsidian). */
export function footnoteOrder(defs: FootnoteDef[], body: string): FootnoteRef[] {
  const defined = new Set(defs.map((def) => def.id))
  const seen = new Set<string>()
  const out: FootnoteRef[] = []
  let match: RegExpExecArray | null
  REF_RE.lastIndex = 0
  while ((match = REF_RE.exec(String(body ?? ''))) !== null) {
    const id = match[1]
    if (seen.has(id) || !defined.has(id)) continue
    seen.add(id)
    out.push({ id, number: out.length + 1 })
  }
  return out
}

/** Llisto final numerado: primero les references usaes (orde del cuerpo)
 * y tres elles les definiciones que na nun es usen (orde de apaición). */
export function orderedFootnotes(defs: FootnoteDef[], body: string): FootnoteEntry[] {
  const refs = footnoteOrder(defs, body)
  const byId = new Map(defs.map((def) => [def.id, def]))
  const out: FootnoteEntry[] = refs.map((ref) => ({ ...(byId.get(ref.id) as FootnoteDef), number: ref.number }))
  const used = new Set(refs.map((ref) => ref.id))
  // de una definición repetida ensin uso val la última (mesmo criterio
  // que el Map byId), pa nun doblar la clave na llista final.
  const lastPos = new Map<string, number>()
  defs.forEach((def, pues) => lastPos.set(def.id, pues))
  defs.forEach((def, pues) => {
    if (used.has(def.id) || lastPos.get(def.id) !== pues) return
    out.push({ ...def, number: out.length + 1 })
  })
  return out
}
