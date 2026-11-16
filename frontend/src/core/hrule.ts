/**
 * Regles horizontales (`---`, `***`, `___`) al estilo de la casa: una
 * llinia fecha de 3+ repeticiones del mesmo signo (con espacios ente
 * elles permitíos) corta'l fluxo de párrafos y pinta un <hr>.
 *
 * Nota: nun se implementa el setext H2 (testo enriba + `---` = título),
 * que es como CommonMark lo resuelve; nes notes de esta casa `---` úsase
 * como separador visual, así que la regla gana siempre.
 */
// Les fontes con corchetes/parentesis de grupo fáense con new RegExp
// (regla de la casa col escáner de literales de esbuild).
const SPACES_RE = new RegExp('\\s', 'g')
const HR_BODY = new RegExp('^(-{3,}|\\*{3,}|_{3,})$')

/** Diz si la llinia es una regla horizontal. */
export function isHorizontalRule(line: string): boolean {
  const squashed = String(line ?? '').replace(SPACES_RE, '')
  if (!squashed) return false
  return HR_BODY.test(squashed)
}
