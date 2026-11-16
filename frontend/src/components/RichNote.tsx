import { useEffect, useRef, useState, type ReactNode } from 'react'
import { matchEmbedLine, resolveWikiTarget, splitFrontmatter, stripHiddenComments, type WikiNodeLike } from '../core/wikilinks'
import { cachePeek, clampPeek, peekKey, PEEK_DELAY_MS, readPeek } from '../core/peek'
import { uniqueHeadingSlug } from '../core/outline'
import { parseNoteProperties } from '../core/noteProperties'
import { detectTables, type TableBlock } from '../core/mdTable'
import { parseTaskLine } from '../core/tasks'
import { extractFootnoteDefs, orderedFootnotes } from '../core/footnotes'
import { parseBlockquote } from '../core/blockquote'
import { isHorizontalRule } from '../core/hrule'
import { parseHighlight } from '../core/highlight'
import { parseStrikethrough } from '../core/strikethrough'
import { parseItalics } from '../core/italics'
import { calloutIcon, detectCalloutBlocks, type CalloutBlock } from '../core/callouts'
import { parseBulletLine } from '../core/bullets'
import { codeCopyText, detectFencedBlocks, type CodeFence } from '../core/codefences'
import { knowledgeBridge } from '../views/libraryShared'

/**
 * Nota completa con formato: títulos, listas, negritas, código, URLs y — lo
 * nuevo — [[wiki-enlaces]] clicables y #etiquetas. Compartida entre la vista
 * clásica de la Biblioteca y la Constelación. Si no se pasan `nodes` los
 * enlaces se pintan como antes (sin resolución) para no romper a nadie.
 */
export type RichNoteProps = {
  content: string
  /** Nodos del vault para saber qué [[enlaces]] tienen destino y cuáles son fantasma. */
  nodes?: WikiNodeLike[]
  onOpenTitle?: (raw: string) => void
  onOpenTag?: (tag: string) => void
  /** Profundidad de embebido (0 la nota en uso); tope de 2 pa cortar ciclos. */
  embedDepth?: number
  /** Si se da, cada título amuesa un botón ¶ que llama con el testo cru
   * del título (ensin los `#`) — el «Copy link to heading» de Obsidian. */
  onHeadingCopy?: (heading: string) => void
  /** Título de sección copiado hoy: el botón ¶ de esi título diz «Copiado». */
  copiedHeading?: string
  /** Si se da, cada bloqueo de código amuesa un botón «Copiar» que llama
   * col testo xunto del bloqueo y la clave de esti (f+llinia de entamo). */
  onCopyCode?: (text: string, blockKey: string) => void
  /** Clave del bloqueo copiado hoy: el so botón diz «Copiado». */
  copiedCode?: string
  /** Si se da, enantes del testo amuésense les propiedaes del frontmatter
   * en chips — el «Properties view» de Obsidian pal YAML plano. */
  showProperties?: boolean
}

// Construidas con new RegExp: los corchetes dobles vuelven locos al escáner
// de literales de esbuild.
const WIKI_TOKEN = new RegExp('^\\[\\[([^\\[\\]\\|#]+)(?:#[^\\[\\]\\|]*)?(?:\\|([^\\[\\]]*))?\\]\\]$')
const INLINE_TOKENS = new RegExp(
  // Negrito+cursiva (`***x***`) delantre del negrito y de la cursiva suelta,
  // pa que el tríplice nun se trocege en dos medios tokens. La fonte va con
  // bandera 'gu': ensin 'u', \\p{...} nun es clas unicode y la rama
  // de etiquetes casaba solo en «p», «L», «N», «{», «}».
  '(\\[\\[[^\\[\\]]+\\]\\]|\\[\\^[^\\[\\]]+\\]|\\*\\*\\*[^*\\n]+\\*\\*\\*|\\*\\*[^*\\n]+\\*\\*|\\*[^*\\s\\n](?:[^*\\n]*[^*\\s\\n])?\\*|==[^=\\n]+==|~~[^~\\n]+~~|`[^`\\n]+`|https?:\\/\\/[^\\s)\\]]+|#[\\p{L}\\p{N}][\\p{L}\\p{N}_/-]*)',
  'gu',
)

function renderInline(text: string, keyBase: string, props: RichNoteProps, fnNumbers?: Map<string, number>): ReactNode[] {
  const out: ReactNode[] = []
  const rest = text
  let cursor = 0
  // Instancia propia pa cada llamada: la recursión (cursiva, resaltado,
  // tachado) compartiría la posición del regex de modulo, el bucle
  // exterior reatopinaría siempre col mesmo token y nun avanzaría jamás.
  const scan = new RegExp(INLINE_TOKENS.source, 'gu')
  let match: RegExpExecArray | null
  while ((match = scan.exec(rest)) !== null) {
    if (match[0].length === 0) { scan.lastIndex++; continue }
    if (match.index < cursor) { scan.lastIndex = cursor; continue }
    if (match.index > cursor) out.push(rest.slice(cursor, match.index))
    const token = match[0]
    const key = `${keyBase}-i${cursor}`
    if (token.startsWith('[[')) {
      const wiki = WIKI_TOKEN.exec(token)
      const raw = (wiki ? wiki[1] : token.slice(2, -2)).trim()
      const alias = wiki && wiki[2] ? wiki[2].trim() : undefined
      const label = alias || raw
      const resolved = props.nodes ? Boolean(resolveWikiTarget(props.nodes, raw)) : undefined
      out.push(
        <WikiLinkTag
          key={key}
          raw={raw}
          label={label}
          resolved={resolved}
          nodes={props.nodes}
          onOpenTitle={props.onOpenTitle}
        />,
      )
    } else if (token.startsWith('[^')) {
      // Referencia de nota al pie: `[^id]` → superindiç [n]; si nun hay
      // definición, cal tal cual (como no Obsidian col refs colgaos).
      const id = token.slice(2, -1)
      const number = fnNumbers ? fnNumbers.get(id) : undefined
      if (number === undefined) out.push(token)
      else out.push(<sup key={key} className="rn-fn-ref" title={`Nota al pie «${id}»`}>[{number}]</sup>)
    } else if (token.startsWith('***')) {
      // Negrito+cursiva: <strong><em> col contenío pasando per renderInline
      // (ensin asteriscos dientro del tramo, la recursión siempre acaba).
      out.push(<strong key={key}><em className="rn-em">{renderInline(token.slice(3, -3), `${key}-bi`, props, fnNumbers)}</em></strong>)
    } else if (token.startsWith('**')) {
      out.push(<strong key={key}>{token.slice(2, -2)}</strong>)
    } else if (token.startsWith('*')) {
      // Cursiva de un solo asterisco: <em> col contenío passando per
      // renderInline (el tramo nun puede lllevar asteriscos, la recursión
      // acaba; si el token nun pasa la guarda de flanking, cal lliteral).
      const inner = parseItalics(token)
      if (inner === null) out.push(token)
      else out.push(<em key={key} className="rn-em">{renderInline(inner, `${key}-e`, props, fnNumbers)}</em>)
    } else if (token.startsWith('==')) {
      // Resaltado al estilo Obsidian: <mark> con el contenío pasando per
      // renderInline (los enllaces internos valen; ensin equals nel tramo,
      // nun hay recursión posible). Si el token nun era válido, cal lliteral.
      const inner = parseHighlight(token)
      if (inner === null) out.push(token)
      else out.push(<mark key={key} className="rn-mark">{renderInline(inner, `${key}-h`, props, fnNumbers)}</mark>)
    } else if (token.startsWith('~~')) {
      // Tachado GFM (como no Obsidian): <del> col contenío passando per
      // renderInline; mesma garantía de terminación que el resaltado —
      // ensin tildes dientro del tramo, la recursión siempre acaba.
      const inner = parseStrikethrough(token)
      if (inner === null) out.push(token)
      else out.push(<del key={key} className="rn-del">{renderInline(inner, `${key}-d`, props, fnNumbers)}</del>)
    } else if (token.startsWith('`')) {
      out.push(<code key={key}>{token.slice(1, -1)}</code>)
    } else if (/^https?:/i.test(token)) {
      out.push(<span key={key} className="kb-link">{token}</span>)
    } else if (token.startsWith('#')) {
      out.push(
        <span
          key={key}
          className="kb-tag"
          title="Filtrar por esta etiqueta"
          onClick={props.onOpenTag ? () => props.onOpenTag?.(token.slice(1).toLowerCase()) : undefined}
        >
          {token}
        </span>,
      )
    } else {
      out.push(token)
    }
    cursor = match.index + token.length
  }
  if (cursor < rest.length) out.push(rest.slice(cursor))
  return out
}

/**
 * Tarjeta de transclusion al estilo Obsidian: la línea `![[Nota]]` entera
 * trae el contenido de otra nota dentro de esta. El cabecero clicable abre
 * la fuente, y la recursión se corta sola a profundidad 2 (A → B → A ya se
 * pinta como enlace, no como otra tarjeta) pa que un ciclo no congele la vista.
 */
function EmbedBlock(props: { raw: string; nodes?: WikiNodeLike[]; depth: number; onOpenTitle?: (raw: string) => void }) {
  const [state, setState] = useState<{ status: string; content: string }>({ status: 'carga', content: '' })
  const raw = props.raw
  const nodes = props.nodes
  useEffect(() => {
    let alive = true
    const node = nodes ? resolveWikiTarget(nodes, raw) : undefined
    const bridge = knowledgeBridge()
    if (!node?.path || !bridge || !bridge.ReadKnowledgeNote) {
      setState({ status: 'miss', content: '' })
      return
    }
    void bridge.ReadKnowledgeNote(node.path)
      .then((doc) => { if (alive) setState({ status: 'ok', content: doc?.content || '' }) })
      .catch(() => { if (alive) setState({ status: 'miss', content: '' }) })
    return () => { alive = false }
  }, [raw, nodes])
  const openTitle = props.onOpenTitle
  const head = (
    <button type="button" className="kb-embed-head" title={`Abrir «${raw}»`} onClick={openTitle ? () => openTitle(raw) : undefined}>
      &#8853; {raw}
    </button>
  )
  if (props.depth >= 2) return <div className="kb-embed kb-embed-deep">{head}<small>…</small></div>
  if (state.status === 'carga') return <div className="kb-embed">{head}<small>Cargando&#8230;</small></div>
  if (state.status === 'miss') return <div className="kb-embed kb-embed-miss">{head}<small>Aún no existe — clic para creala</small></div>
  return (
    <div className="kb-embed">
      {head}
      <div className="kb-embed-body">
        <RichNote content={state.content} nodes={nodes} embedDepth={props.depth + 1} onOpenTitle={props.onOpenTitle} />
      </div>
    </div>
  )
}

/**
 * Enlace [[wiki]] con vista rapida: si el destino existe, al dejar el ratón
 * quieto un poco encima (PEEK_DELAY_MS) se abre una tarjeta flotante con el
 * contenido de la otra nota, leida por el puente y cachéada por destino. El
 * clic sigue haciendo lo de siempre (abrir; y en los fantasmas, crearla).
 */
function WikiLinkTag(props: {
  raw: string
  label: string
  resolved: boolean | undefined
  nodes?: WikiNodeLike[]
  onOpenTitle?: (raw: string) => void
}) {
  const [peek, setPeek] = useState<null | { status: string; content: string; x: number; y: number }>(null)
  const timerRef = useRef(0)
  const aliveRef = useRef(true)
  useEffect(() => () => { aliveRef.current = false; window.clearTimeout(timerRef.current) }, [])
  const clases = props.resolved === false ? 'kb-link kb-wikilink ghost' : 'kb-link kb-wikilink'
  const titulo = props.resolved === false ? 'Aún no existe — clic para crearla' : `Abrir «${props.raw}»`
  return (
    <span
      className={clases}
      title={titulo}
      onClick={props.onOpenTitle ? () => { window.clearTimeout(timerRef.current); setPeek(null); props.onOpenTitle?.(props.raw) } : undefined}
      onMouseEnter={(event) => {
        if (props.resolved !== true) return
        const host = event.currentTarget as HTMLElement | null
        if (!host) return
        const rect = host.getBoundingClientRect()
        const pues = clampPeek({ left: rect.left, top: rect.top, bottom: rect.bottom }, window.innerWidth, window.innerHeight)
        const key = peekKey(props.raw)
        window.clearTimeout(timerRef.current)
        timerRef.current = window.setTimeout(() => {
          if (!aliveRef.current) return
          const cached = readPeek(key)
          if (cached !== null) { setPeek({ status: 'ok', content: cached, x: pues.x, y: pues.y }); return }
          setPeek({ status: 'carga', content: '', x: pues.x, y: pues.y })
          const node = props.nodes ? resolveWikiTarget(props.nodes, props.raw) : undefined
          const bridge = knowledgeBridge()
          if (!node?.path || !bridge || !bridge.ReadKnowledgeNote) {
            setPeek((prev) => (prev ? { ...prev, status: 'miss' } : prev))
            return
          }
          void bridge.ReadKnowledgeNote(node.path)
            .then((doc) => {
              if (!aliveRef.current) return
              const content = doc?.content || ''
              cachePeek(key, content)
              setPeek({ status: 'ok', content, x: pues.x, y: pues.y })
            })
            .catch(() => { if (aliveRef.current) setPeek((prev) => (prev ? { ...prev, status: 'miss' } : prev)) })
        }, PEEK_DELAY_MS)
      }}
      onMouseLeave={() => { window.clearTimeout(timerRef.current); setPeek(null) }}
    >
      {props.label}
      {peek && (
        <span
          className="kb-peek"
          role="dialog"
          onClick={(event) => event.stopPropagation()}
          aria-label={`Vista rápida de «${props.raw}»`}
          style={{ left: `${peek.x}px`, top: `${peek.y}px` }}
        >
          {peek.status === 'carga' && <small>Cargando…</small>}
          {peek.status === 'miss' && <small>Aún no existe</small>}
          {peek.status === 'ok' && <RichNote content={peek.content} nodes={props.nodes} embedDepth={2} onOpenTitle={props.onOpenTitle} />}
        </span>
      )}
    </span>
  )
}

export function RichNote(props: RichNoteProps) {
  const { body: rawBody, front } = splitFrontmatter(props.content || '')
  // Los «%%comentarios escondidos%%» de Obsidian desapaecen enantes de
  // partir en llinies: así la vista clásica, la transclusión y el
  // hover-peek (que renderiza vía RichNote) los escuenden toos a la vez.
  const body = stripHiddenComments(rawBody)
  // Notes al pie: les definiciones salíen del fluxo y van a la cola
  // numberaes nel orde de la primera referencia (core/footnotes).
  const fnSplit = extractFootnoteDefs(body)
  const footnotes = orderedFootnotes(fnSplit.defs, fnSplit.body)
  const fnNumbers = new Map(footnotes.map((entry) => [entry.id, entry.number]))
  const lines = fnSplit.body.replace(/\r\n?/g, '\n').split('\n')
  const rendered: ReactNode[] = []
  let lastWasBreak = false
  // Anclaxes pa les chips del índiz (core/outline): el mesmo camín de
  // deduplicáo «alfa», «alfa-1»… pa que el atolo cueya ente el título xusto.
  const slugSeen = new Map<string, number>()
  // Bloques de código ``` / ~~ pre-detectaos: el contenío es lliteral
  // (core/codefences). Tienen prioridad: tables y callouts nun anicien
  // bloque dalguno dientro de un cerrado de código.
  const fenceByStart = new Map<number, CodeFence>()
  const consumed = new Set<number>()
  for (const block of detectFencedBlocks(lines)) {
    fenceByStart.set(block.start, block)
    for (let k = block.start; k < block.end; k++) consumed.add(k)
  }
  // Tables GFM pre-detectaes: les files de un bloque cómense como bloque
  // y no como párrafos sueltos (core/mdTable, como no Obsidian).
  const tableByStart = new Map<number, TableBlock>()
  for (const block of detectTables(lines)) {
    // Un bloque que solaprase con otro ya reclamáo (cerrado de código, otra
    // tabla) nun se pinta: el formato que llegó primero manda.
    let libre = true
    for (let k = block.start; k < block.end; k++) if (consumed.has(k)) { libre = false; break }
    if (!libre) continue
    tableByStart.set(block.start, block)
    for (let k = block.start; k < block.end; k++) consumed.add(k)
  }
  // Callouts de Obsidian (`> [!tipo] Titulo`) pre-detectaos: la cabecera
  // abre bloque, el cuerpo es el conxunto de llinies de cita siguientes
  // (core/callouts). Les sos llinies cómense también como ya consumes.
  const calloutByStart = new Map<number, CalloutBlock>()
  for (const block of detectCalloutBlocks(lines)) {
    let libre = true
    for (let k = block.start; k < block.end; k++) if (consumed.has(k)) { libre = false; break }
    if (!libre) continue
    calloutByStart.set(block.start, block)
    for (let k = block.start; k < block.end; k++) consumed.add(k)
  }
  lines.forEach((line, index) => {
    const key = `l${index}`
    const fence = fenceByStart.get(index)
    if (fence) {
      // Bloqueo de código: testo lliteral, ensin formato inline ni
      // enllaces (esa es la gracia); la idioma, si lo hay, como distintivo.
      rendered.push(
        <pre key={key} className="rn-pre">
          {fence.lang !== '' && <span className="rn-pre-lang">{fence.lang}</span>}
          <code>{codeCopyText(fence.lines)}</code>
          {props.onCopyCode && (
            <button
              type="button"
              className="rn-pre-copy"
              title="Copiar esti bloqueo de código entero"
              onClick={() => props.onCopyCode?.(codeCopyText(fence.lines), `f${fence.start}`)}
            >
              {props.copiedCode === `f${fence.start}` ? 'Copiado' : 'Copiar'}
            </button>
          )}
        </pre>,
      )
      lastWasBreak = false
      return
    }
    const table = tableByStart.get(index)
    if (table) {
      const [headRow, ...bodyRows] = table.rows
      rendered.push(
        <table key={key} className="rn-table">
          <thead><tr>{headRow.map((cell, col) => <th key={`c${col}`}>{renderInline(cell, `${key}-h${col}`, props, fnNumbers)}</th>)}</tr></thead>
          {bodyRows.length > 0 && <tbody>{bodyRows.map((row, rIndex) => <tr key={`r${rIndex}`}>{row.map((cell, col) => <td key={`c${col}`}>{renderInline(cell, `${key}-${rIndex}-${col}`, props, fnNumbers)}</td>)}</tr>)}</tbody>}
        </table>,
      )
      lastWasBreak = false
      return
    }
    const callout = calloutByStart.get(index)
    if (callout) {
      // Caxa destaca al estilo Obsidian: cabecera con icono + título (si
      // vien vacío, el nome del tipo hace de título, como nel programa añal).
      const headTitle = callout.header.title || callout.header.kind
      rendered.push(
        <div key={key} className="rn-callout">
          <div className="rn-callout-head"><span className="rn-callout-icon">{calloutIcon(callout.header.kind)}</span><span className="rn-callout-title">{headTitle}</span></div>
          {callout.body.length > 0 && <div className="rn-callout-body">{callout.body.map((entry, bIndex) => {
            const bKey = `b${bIndex}`
            const inTask = parseTaskLine(entry)
            if (inTask) {
              // Xera dientro de la caxa: la mesma pinta que fuera, pero
              // ensin alcuentro — la caxa es llectura, no editor.
              return <div key={bKey} className="kb-li kb-task" style={inTask.indent > 0 ? { marginLeft: `${Math.min(12, inTask.indent) * 12}px` } : undefined}><span className="rn-task-box">{inTask.checked ? '☑' : '☐'}</span>{renderInline(inTask.text, `${bKey}-t`, props, fnNumbers)}</div>
            }
            const inBullet = parseBulletLine(entry)
            if (inBullet) {
              // Viñeta dientro de la caxa, coles mesmes regles que fuera.
              const inOrdered = inBullet.marker.endsWith('.')
              return <div key={bKey} className={inOrdered ? 'kb-li kb-li-ordered' : 'kb-li'} style={inBullet.indent > 0 ? { marginLeft: `${Math.min(12, inBullet.indent) * 12}px` } : undefined}>{inOrdered && <span className="rn-li-num">{inBullet.marker}</span>}{renderInline(inBullet.text, bKey, props, fnNumbers)}</div>
            }
            return <div key={bKey}>{renderInline(entry, bKey, props, fnNumbers)}</div>
          })}</div>}
        </div>,
      )
      lastWasBreak = false
      return
    }
    if (consumed.has(index)) return
    if (isHorizontalRule(line)) {
      // Separador visual: --- / *** / ___ (la casa nun hace setext H2, ver
      // core/hrule). Corta el fluxo de párrafos ensin dejar rastro de testo.
      rendered.push(<hr key={key} className="rn-hr" />)
      lastWasBreak = false
      return
    }
    const heading = line.match(/^(#{1,5})\s+(.+)$/)
    if (heading) {
      const headingText = heading[2].trim()
      const inner = renderInline(headingText, key, props, fnNumbers)
      // El ¶ de todo vida pa anclar seiciones: visible siempre (el clic
      // sintético de automatización nun pasa per hover) y discreto.
      const kids: ReactNode[] = [inner]
      if (props.onHeadingCopy) {
        kids.push(<button key={`${key}-h`} type="button" className="rn-copy-heading" title="Copiar el enllaz a esta sección, como «Copy link to heading» n Obsidian" onClick={() => props.onHeadingCopy?.(headingText)}>{props.copiedHeading === headingText ? 'Copiado' : '¶'}</button>)
      }
      if (heading[1].length === 1) rendered.push(<h3 key={key} data-heading={uniqueHeadingSlug(headingText, slugSeen)}>{kids}</h3>)
      else if (heading[1].length === 2) rendered.push(<h4 key={key} data-heading={uniqueHeadingSlug(headingText, slugSeen)}>{kids}</h4>)
      else rendered.push(<h5 key={key} data-heading={uniqueHeadingSlug(headingText, slugSeen)}>{kids}</h5>)
      lastWasBreak = false
      return
    }
    const task = parseTaskLine(line)
    if (task) {
      // Xera de Obsidian: caixa ☐/☑ + testo con formato. Ensin clic (la
      // vista de llectura nun muta el fichero; el toggle editado vien ya
      // nel mou de edición normal).
      rendered.push(<div key={key} className="kb-li kb-task" style={task.indent > 0 ? { marginLeft: `${Math.min(12, task.indent) * 12}px` } : undefined}><span className="rn-task-box">{task.checked ? '☑' : '☐'}</span>{renderInline(task.text, `${key}-t`, props, fnNumbers)}</div>)
      lastWasBreak = false
      return
    }
    const bullet = parseBulletLine(line)
    if (bullet) {
      // Viñetes de Obsidian: el sangrado inicial es nivel (mesmo trato que
      // les xeres) y nos numberaos el númbero quita la viñeta de punto.
      const ordered = bullet.marker.endsWith('.')
      rendered.push(<div key={key} className={ordered ? 'kb-li kb-li-ordered' : 'kb-li'} style={bullet.indent > 0 ? { marginLeft: `${Math.min(12, bullet.indent) * 12}px` } : undefined}>{ordered && <span className="rn-li-num">{bullet.marker}</span>}{renderInline(bullet.text, key, props, fnNumbers)}</div>)
      lastWasBreak = false
      return
    }
    const embed = matchEmbedLine(line)
    if (embed) {
      rendered.push(<EmbedBlock key={key} raw={embed} nodes={props.nodes} depth={props.embedDepth ?? 0} onOpenTitle={props.onOpenTitle} />)
      lastWasBreak = false
      return
    }
    const quote = parseBlockquote(line)
    if (quote) {
      // Cita al estilo Obsidian: regueta esquierda + sangrado según la
      // profundidad del anidamiento (> > ...). El testo sigue per renderInline.
      rendered.push(<div key={key} className="rn-quote" style={quote.depth > 1 ? { marginLeft: `${Math.min(6, quote.depth - 1) * 14}px` } : undefined}>{renderInline(quote.content, `${key}-q`, props, fnNumbers)}</div>)
      lastWasBreak = false
      return
    }
    if (!line.trim()) {
      if (!lastWasBreak && rendered.length) { rendered.push(<br key={key} />); lastWasBreak = true }
      return
    }
    rendered.push(<span key={key}>{renderInline(line, key, props, fnNumbers)}</span>)
    rendered.push(<br key={`${key}b`} />)
    lastWasBreak = true
  })
  // El párrafo final no necesita el salto suelto.
  if (lastWasBreak && rendered.length) rendered.pop()
  // Propiedaes del frontmatter (opcional): chips enantes del testo, como
  // el panel «Properties» de Obsidian pal YAML plano de la casa.
  const entries = props.showProperties ? parseNoteProperties(front) : []
  const panel = entries.length > 0 && <div className="rn-props">{entries.map((entry) => <span key={entry.key} className="rn-prop">{`${entry.key}: ${entry.value || '—'}`}</span>)}</div>
  const footSection = footnotes.length > 0 && <div className="rn-footnotes">{footnotes.map((entry) => <div key={entry.id} className="rn-fn"><sup>[{entry.number}]</sup> {renderInline(entry.body, `fn-${entry.id}`, props, fnNumbers)}</div>)}</div>
  return <div className="knowledge-note-body">{panel}{rendered}{footSection}</div>
}
