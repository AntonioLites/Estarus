/**
 * Resaltado `==testo==` al estilo de Obsidian: la vista estrema estos
 * tokens per `INLINE_TOKENS` (la alternativa `==[^=\\n]+==`) y pásalo
 * per aquí pa sacar el contenío que va dientro del <mark>.
 */
// Les fontes con corchetes/parentesis de grupo fáense con new RegExp
// (regla de la casa col escáner de literales de esbuild).
const HL_FULL = new RegExp('^==([^=\\n]+)==$')

/** Diz si el token es un par `==..==` y devuelve el so contenío, o null. */
export function parseHighlight(token: string): string | null {
  const match: RegExpExecArray | null = HL_FULL.exec(String(token ?? ''))
  return match ? match[1] : null
}
