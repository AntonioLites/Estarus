/**
 * Cursiva de `*testo*` al estilo de Obsidian: la vista estrema estos
 * tokens per `INLINE_TOKENS` (la alternativa `*..*`, asitiada tres del
 * treme de la negrita, que gana siempre na mesma posición) y pásalo
 * per aquí pa sacar el contenío que va dientro del <em>.
 *
 * Guarda propia esixente pa nun fablar falsos cursivos: el tramo
 * tien que entamar enantes y después de un signo no-espacio, así
 * que `2 * 3 * 4` (multplicaciones con espacios) nun se cursiva —
 * como no Obsidian colos sos flanking rules. Los casos raros de
 * les formes (`***a***`) quédense como testo lliteral con les
 * asteriscos visibles: nota bene, no hay recursión asteriscada.
 */
// Les fontes con corchetes/parentesis de grupo fáense con new RegExp
// (regla de la casa col escáner de literales de esbuild).
const ITAL_FULL = new RegExp('^\\*([^*\\s\\n](?:[^*\\n]*[^*\\s\\n])?)\\*$')

/** Diz si el token es un par `*..*` válido y devuelve el so contenío, o null. */
export function parseItalics(token: string): string | null {
  const match: RegExpExecArray | null = ITAL_FULL.exec(String(token ?? ''))
  return match ? match[1] : null
}
