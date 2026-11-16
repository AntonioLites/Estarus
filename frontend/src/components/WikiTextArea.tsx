import { useRef, useState } from 'react'
import { CalendarDays } from 'lucide-react'
import { applyTagInsert, applyWikiInsert, insertAtCaret, suggestTagInsert, suggestWikiInsert, type WikiCandidate, type WikiSuggestState } from '../core/editorWiki'

/**
 * Area de texto de la bóveda con las tres mañas de Obsidian pegadas:
 * al abrir `[[` aparece la lista de notas candidatas, al abrir `#` la de
 * etiquetas conoicías (flechas para elegir, ↵ o Tab para insertar, Esc
 * para cerrar) y Ctrl+S guarda sin sacar las manos del teclado. Toda la
 * lógica dura vive en `core/editorWiki`, aqui sólo se pinta y se escucha.
 */
export function WikiTextArea({
  value,
  onChange,
  titles,
  tags,
  className,
  onCtrlS,
  ariaLabel,
  insertText,
}: {
  value: string
  onChange: (next: string) => void
  /** Títulos pelaos o pares {title, aliases}: las aliases también abren la llista. */
  titles: WikiCandidate[]
  tags?: string[]
  className: string
  onCtrlS?: () => void
  ariaLabel?: string
  /** Si se da, amuestra el botón «Inxertar data»: llama a la función y
   * inxerta lo que devuelva na posición del cursor (data ISO na casa). */
  insertText?: () => string
}) {
  const areaRef = useRef<HTMLTextAreaElement | null>(null)
  const [suggest, setSuggest] = useState<WikiSuggestState | null>(null)
  const [cursor, setCursor] = useState(0)

  const refresh = (element: HTMLTextAreaElement) => {
    const caret = element.selectionStart ?? element.value.length
    setSuggest(
      // El `[[` tiene preferencia: si los dos estuvieran abiertos a la vez
      // (improbábel, pero mandón), el autor quixo el enlaze primero.
      suggestWikiInsert(element.value, caret, titles) ??
      (tags && tags.length ? suggestTagInsert(element.value, caret, tags) : null),
    )
    setCursor(0)
  }

  const pick = (index: number) => {
    const element = areaRef.current
    const state = suggest
    if (!element || !state) return
    const wanted = state.items[index]
    if (!wanted) return
    const caret = element.selectionStart ?? element.value.length
    const done = state.kind === 'tag'
      ? applyTagInsert(element.value, caret, state.from, wanted.title)
      : applyWikiInsert(element.value, caret, state.from, wanted.title)
    onChange(done.value)
    setSuggest(null)
    requestAnimationFrame(() => {
      element.focus()
      element.setSelectionRange?.(done.caret, done.caret)
    })
  }

  // «Insert current date» de les plantíes de Obsidian: el padre diz qué se
  // inxerta (data ISO, en la casa) y nosotro lo ponemos onde'l cursor,
  // pintando la seleición si la hay. La lógica pura vive en insertAtCaret.
  const insertChunk = () => {
    const element = areaRef.current
    if (!element || !insertText) return
    const chunk = insertText()
    if (!chunk) return
    const done = insertAtCaret(element.value, element.selectionStart ?? element.value.length, element.selectionEnd ?? element.value.length, chunk)
    onChange(done.value)
    requestAnimationFrame(() => {
      element.focus()
      element.setSelectionRange?.(done.caret, done.caret)
    })
  }

  return (
    <div className="kb-editor-wrap">
      {insertText && (
        <button type="button" className="kb-insert-date" title="Inxertar la data de hoy na posición del cursor, como «Insert current date» de les plantíes d Obsidian" onMouseDown={(event) => event.preventDefault()} onClick={insertChunk}><CalendarDays size={13} /> Inxertar data</button>
      )}
      <textarea
        ref={areaRef}
        className={className}
        value={value}
        aria-label={ariaLabel}
        spellCheck={false}
        onChange={(event) => {
          onChange(event.target.value)
          refresh(event.target)
        }}
        onKeyDown={(event) => {
          if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's') {
            event.preventDefault()
            onCtrlS?.()
            return
          }
          if (!suggest) return
          if (event.key === 'ArrowDown') {
            event.preventDefault()
            setCursor((cursor + 1) % suggest.items.length)
          } else if (event.key === 'ArrowUp') {
            event.preventDefault()
            setCursor((cursor + suggest.items.length - 1) % suggest.items.length)
          } else if (event.key === 'Enter' || event.key === 'Tab') {
            event.preventDefault()
            pick(cursor)
          } else if (event.key === 'Escape') {
            event.preventDefault()
            setSuggest(null)
          }
        }}
        onBlur={() => setSuggest(null)}
      />
      {suggest && (
        <div className="kb-suggest" role="listbox" aria-label={suggest.kind === 'tag' ? 'Sugerencias de etiquetas' : 'Sugerencias de enlaces'}>
          {suggest.items.map((item, index) => (
            <button
              key={`${item.title}#${index}`}
              type="button"
              role="option"
              aria-selected={index === cursor}
              className={index === cursor ? 'cur' : ''}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => pick(index)}
            >
              <span>{suggest.kind === 'tag' ? `#${item.title}` : item.title}</span>
            </button>
          ))}
          <small><kbd>↑</kbd><kbd>↓</kbd> elegir · <kbd>↵</kbd> {suggest.kind === 'tag' ? 'etiquetar' : 'enlazar'} · <kbd>Esc</kbd> cerrar</small>
        </div>
      )}
    </div>
  )
}
