/**
 * Tachado `~~testo~~` al estilo de Obsidian (el GFM del markdown de tola
 * vida): la vista estrema estos tokens per `INLINE_TOKENS` (la
 * alternativa `~~[^~\\n]+~~`) y pásalo per aquí pa sacar el contenío
 * que va dientro del <del>.
 */
// Les fontes con corchetes/parentesis de grupo fáense con new RegExp
// (regla de la casa col escáner de literales de esbuild).
const DEL_FULL = new RegExp('^~~([^~\\n]+)~~$')

/** Diz si el token es un par `~~..~~` y devuelve el so contenío, o null. */
export function parseStrikethrough(token: string): string | null {
  const match: RegExpExecArray | null = DEL_FULL.exec(String(token ?? ''))
  return match ? match[1] : null
}
