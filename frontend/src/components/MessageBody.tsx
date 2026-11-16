import { CheckCircle2, ChevronRight, Copy, ExternalLink, Eye, FileCode2, FilePenLine, Terminal, Wrench, XCircle } from 'lucide-react'
import { memo, useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type ReactNode } from 'react'
import { appBridge } from '../core/bridge'
import {
  ensureScopedSelectAll,
  isSelectAllChord,
  rememberScopedSelectHost,
  selectElementContents,
} from '../core/scopedSelect'
import { useExpandAnchor } from '../core/threadAnchor'

type Block =
  | { kind: 'text'; text: string }
  | { kind: 'code'; language: string; filename: string; code: string }
  | { kind: 'diff'; filename: string; code: string }
  | { kind: 'tool'; title: string; body: string }

type DiffLineKind = 'addition' | 'deletion' | 'context' | 'hunk' | 'meta'

type DiffLine = {
  content: string
  kind: DiffLineKind
  marker: string
}

type InlinePart =
  | { kind: 'text'; text: string }
  | { kind: 'bold'; text: string }
  | { kind: 'code'; text: string }
  | { kind: 'link'; href: string; label: string }
  | { kind: 'image'; src: string; alt: string }

type RichPart =
  | InlinePart
  | { kind: 'break' }
  | { kind: 'heading'; level: 1 | 2 | 3; text: string }
  | { kind: 'list-item'; text: string }

const HTML_IMG = /<img[^>]+src=["']([^"']+)["'][^>]*>/i
const IMAGE_EXT = /\.(png|jpe?g|gif|webp|bmp|svg)(\?.*)?$/i
const MD_IMAGE = /!\[([^\]]*)\]\(([^)\s]+)(?:\s+"[^"]*")?\)/
const MD_LINK = /\[([^\]]+)\]\(([^)\s]+)(?:\s+"[^"]*")?\)/
const BARE_URL = /https?:\/\/[^\s<>()\[\]{}"']+/i
const WIN_PATH = /(?:[A-Za-z]:\\|\\\\)[^\n|*?"<>]+?\.(?:png|jpe?g|gif|webp|bmp|svg)\b/i
const POSIX_PATH = /(?:\/[\w .@%+=~-]+)+\.(?:png|jpe?g|gif|webp|bmp|svg)\b/i

const bridge = () => appBridge<{
  ReadMediaDataURL?: (path: string) => Promise<string>
  OpenExternalURL?: (url: string) => void
  OpenHTMLPreview?: (html: string, filename: string) => Promise<string>
}>()

function inferFilename(language: string, code: string) {
  const first = code.split('\n')[0]?.trim() || ''
  if (first.startsWith('// ') && first.includes('.')) return first.slice(3).trim()
  if (first.startsWith('# ') && first.includes('.')) return first.slice(2).trim()
  const map: Record<string, string> = {
    ts: 'snippet.ts',
    tsx: 'snippet.tsx',
    js: 'snippet.js',
    jsx: 'snippet.jsx',
    go: 'snippet.go',
    py: 'snippet.py',
    python: 'snippet.py',
    ps1: 'script.ps1',
    powershell: 'script.ps1',
    cmd: 'script.cmd',
    bash: 'script.sh',
    shell: 'script.sh',
    diff: 'changes.diff',
    patch: 'changes.patch',
    json: 'data.json',
    css: 'styles.css',
    html: 'index.html',
  }
  return map[language.toLowerCase()] || (language ? `snippet.${language}` : 'snippet.txt')
}

function looksLikeDiff(code: string) {
  const lines = code.replace(/\r\n?/g, '\n').split('\n').filter(Boolean)
  if (lines.length < 2) return false
  let plus = 0
  let minus = 0
  for (const line of lines.slice(0, 80)) {
    if (line.startsWith('+') && !line.startsWith('+++')) plus += 1
    if (line.startsWith('-') && !line.startsWith('---')) minus += 1
    if (line.startsWith('@@') || line.startsWith('diff --git')) return true
  }
  return plus + minus >= 2 && plus + minus >= Math.ceil(lines.length * 0.35)
}

export function parseDiffPreview(diffText: string) {
  const lines = diffText.replace(/\r\n?/g, '\n').split('\n').map((line): DiffLine => {
    if (line.startsWith('diff --git') || line.startsWith('index ')) {
      return { content: line, kind: 'meta', marker: '' }
    }
    if (line.startsWith('--- ') || line.startsWith('+++ ')) {
      return { content: line.slice(4), kind: 'meta', marker: line.slice(0, 3) }
    }
    if (line.startsWith('@@')) {
      const synthetic = line.match(/^@@\s*edit(?:\s+(\d+))?\s*@@$/i)
      return {
        content: synthetic ? (synthetic[1] ? `Edición ${synthetic[1]}` : 'Edición') : line,
        kind: 'hunk',
        marker: '',
      }
    }
    if (line.startsWith('+')) return { content: line.slice(1), kind: 'addition', marker: '+' }
    if (line.startsWith('-')) return { content: line.slice(1), kind: 'deletion', marker: '−' }
    if (line.startsWith(' ')) return { content: line.slice(1), kind: 'context', marker: '' }
    return { content: line, kind: 'context', marker: '' }
  })
  return {
    additions: lines.filter((line) => line.kind === 'addition').length,
    deletions: lines.filter((line) => line.kind === 'deletion').length,
    lines,
  }
}

export function parseAssistantBlocks(content: string): Block[] {
  const blocks: Block[] = []
  const source = (content || '').replace(/\r\n?/g, '\n')
  // Complete fences or an open fence still streaming (no closing ``` yet).
  const fence = /```([^\n`]*)\n?([\s\S]*?)(?:```|$)/g
  let last = 0
  let match: RegExpExecArray | null
  while ((match = fence.exec(source)) !== null) {
    // Bare ``` with nothing after — ignore (still typing the fence).
    const matchedClose = match[0].startsWith('```') && match[0].endsWith('```') && match[0].length >= 6
    const openOnly = match[0] === '```' || /^```[^\n`]*$/.test(match[0])
    if (openOnly && !matchedClose && match.index + match[0].length >= source.length) {
      if (match.index > last) {
        const text = source.slice(last, match.index).trim()
        if (text) blocks.push({ kind: 'text', text })
      }
      last = source.length
      break
    }

    if (match.index > last) {
      const text = source.slice(last, match.index).trim()
      if (text) blocks.push({ kind: 'text', text })
    }
    const meta = (match[1] || '').trim()
    const code = (match[2] || '').replace(/\n$/, '')
    const parts = meta.split(/\s+/).filter(Boolean)
    const language = parts[0] || ''
    const filenameHint = parts.slice(1).join(' ')
    const lowerLang = language.toLowerCase()
    if (lowerLang === 'tool') {
      blocks.push({ kind: 'tool', title: filenameHint || 'Herramienta', body: code })
    } else if (lowerLang === 'diff' || lowerLang === 'patch' || looksLikeDiff(code)) {
      blocks.push({ kind: 'diff', filename: filenameHint || inferFilename(language || 'diff', code), code })
    } else if (codeLooksReady(code, Boolean(matchedClose))) {
      blocks.push({
        kind: 'code',
        language: language || 'text',
        filename: filenameHint || inferFilename(language, code),
        code,
      })
    } else if (language && !matchedClose) {
      // Fence opened while streaming but still empty — don't flash a blank editor.
      blocks.push({
        kind: 'code',
        language: language || 'text',
        filename: filenameHint || inferFilename(language, code),
        code: '// Escribiendo código…',
      })
    }
    last = match.index + match[0].length
    if (!matchedClose && last < source.length) {
      // Unclosed fence consumed to EOF via `$`; stop.
      last = source.length
    }
  }
  if (last < source.length) {
    const text = source.slice(last).trim()
    if (text) blocks.push({ kind: 'text', text })
  }

  if (blocks.length === 1 && blocks[0].kind === 'text') {
    const toolSplit = blocks[0].text.split(/(?=^### )/m)
    if (toolSplit.length > 1) {
      const rebuilt: Block[] = []
      for (const chunk of toolSplit) {
        const trimmed = chunk.trim()
        if (!trimmed) continue
        if (trimmed.startsWith('### ')) {
          const nl = trimmed.indexOf('\n')
          const title = (nl >= 0 ? trimmed.slice(4, nl) : trimmed.slice(4)).trim()
          const body = nl >= 0 ? trimmed.slice(nl + 1).trim() : ''
          rebuilt.push({ kind: 'tool', title, body })
        } else {
          rebuilt.push({ kind: 'text', text: trimmed })
        }
      }
      return rebuilt
    }
    // Unfenced multi-line code → still show as code window.
    if (looksLikeUnfencedCode(blocks[0].text)) {
      return [{
        kind: 'code',
        language: guessLanguage(blocks[0].text),
        filename: inferFilename(guessLanguage(blocks[0].text), blocks[0].text),
        code: blocks[0].text,
      }]
    }
  }

  return blocks.length ? blocks : [{ kind: 'text', text: source }]
}

function codeLooksReady(code: string, closed: boolean) {
  const compact = code.replace(/\s+/g, '')
  if (compact.length >= 12) return true
  if (closed && compact.length >= 1) return true
  return false
}

function looksLikeUnfencedCode(text: string) {
  const lines = text.replace(/\r\n?/g, '\n').split('\n')
  if (lines.length < 5) return false
  if (/^```/m.test(text)) return false
  let hits = 0
  for (const line of lines.slice(0, 60)) {
    const t = line.trim()
    if (!t) continue
    if (
      /^(func |def |class |import |from |package |const |let |var |type |interface |#include|using |SELECT |CREATE |fn |pub |fn |export |return |if \(|for \(|while \()/i.test(t)
      || /[{};]$/.test(t)
      || /^(    |\t)/.test(line)
    ) {
      hits += 1
    }
  }
  const nonEmpty = lines.filter((l) => l.trim()).length
  return hits >= 4 && hits >= Math.ceil(nonEmpty * 0.45)
}

function guessLanguage(code: string) {
  if (/\bpackage main\b|\bfunc\s+\w+\(/.test(code)) return 'go'
  if (/\bdef\s+\w+\(|\bimport\s+\w+/.test(code) && !/from\s+['"]/.test(code)) return 'python'
  if (/\b(interface|type)\s+\w+|:\s*\w+(\[\])?;/.test(code) && /import\s+.*from\s+['"]/.test(code)) return 'ts'
  if (/<\/?(div|span|html|body)\b/i.test(code)) return 'html'
  if (/\b(function|const|let|=>)\b/.test(code)) return 'js'
  if (/^\s*(\.|#?)[\w-]+\s*\{/m.test(code)) return 'css'
  if (/^\$|Get-|Write-Host|Param\(/.test(code)) return 'powershell'
  return 'text'
}

function isImageSrc(src: string) {
  const value = src.trim()
  if (!value) return false
  if (value.startsWith('data:image/')) return true
  if (IMAGE_EXT.test(value)) return true
  if (/^https?:\/\//i.test(value) && /[?&](format|fm)=(jpg|jpeg|png|webp|gif)/i.test(value)) return true
  return false
}

function isLocalPath(src: string) {
  return /^[A-Za-z]:[\\/]/.test(src) || src.startsWith('\\\\') || (src.startsWith('/') && !src.startsWith('//'))
}

function parseInline(text: string): InlinePart[] {
  const parts: InlinePart[] = []
  let rest = text
  while (rest.length) {
    const candidates: Array<{ index: number; length: number; part: InlinePart }> = []
    const htmlImg = rest.match(HTML_IMG)
    if (htmlImg?.index != null) {
      candidates.push({ index: htmlImg.index, length: htmlImg[0].length, part: { kind: 'image', alt: '', src: htmlImg[1] } })
    }
    const img = rest.match(MD_IMAGE)
    if (img?.index != null) {
      candidates.push({ index: img.index, length: img[0].length, part: { kind: 'image', alt: img[1] || '', src: img[2] } })
    }
    const link = rest.match(MD_LINK)
    if (link?.index != null) {
      candidates.push({ index: link.index, length: link[0].length, part: { kind: 'link', label: link[1], href: link[2] } })
    }
    const url = rest.match(BARE_URL)
    if (url?.index != null) {
      const href = url[0].replace(/[.,;:!?)]+$/, '')
      candidates.push({
        index: url.index,
        length: href.length,
        part: isImageSrc(href) ? { kind: 'image', alt: '', src: href } : { kind: 'link', label: href, href },
      })
    }
    const win = rest.match(WIN_PATH)
    if (win?.index != null) {
      candidates.push({ index: win.index, length: win[0].length, part: { kind: 'image', alt: '', src: win[0] } })
    }
    const posix = rest.match(POSIX_PATH)
    if (posix?.index != null) {
      candidates.push({ index: posix.index, length: posix[0].length, part: { kind: 'image', alt: '', src: posix[0] } })
    }
    const bold = rest.match(/\*\*([^*]+)\*\*/)
    if (bold?.index != null) {
      candidates.push({ index: bold.index, length: bold[0].length, part: { kind: 'bold', text: bold[1] } })
    }
    // `código inline`: la tilde gana a rutas y URLs que caigan dentro, porque
    // el candidato empieza una posición antes (en la propia tilde).
    const code = rest.match(/`([^`\n]+)`/)
    if (code?.index != null) {
      candidates.push({ index: code.index, length: code[0].length, part: { kind: 'code', text: code[1] } })
    }

    if (!candidates.length) {
      parts.push({ kind: 'text', text: rest })
      break
    }
    candidates.sort((a, b) => a.index - b.index || b.length - a.length)
    const next = candidates[0]
    if (next.index > 0) parts.push({ kind: 'text', text: rest.slice(0, next.index) })
    parts.push(next.part)
    rest = rest.slice(next.index + next.length)
  }
  return parts
}

export function parseRichText(content: string): RichPart[] {
  const lines = (content || '').replace(/\r\n?/g, '\n').split('\n')
  const parts: RichPart[] = []
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]
    const heading = line.match(/^(#{1,3})\s+(.+)$/)
    if (heading) {
      parts.push({ kind: 'heading', level: heading[1].length as 1 | 2 | 3, text: heading[2].trim() })
      continue
    }
    const bullet = line.match(/^[-*]\s+(.+)$/)
    if (bullet) {
      parts.push({ kind: 'list-item', text: bullet[1].trim() })
      continue
    }
    const ordered = line.match(/^\d+\.\s+(.+)$/)
    if (ordered) {
      parts.push({ kind: 'list-item', text: ordered[1].trim() })
      continue
    }
    parts.push(...parseInline(line))
    if (i < lines.length - 1) parts.push({ kind: 'break' })
  }
  return parts
}

function ChatImage({ src, alt }: { src: string; alt: string }) {
  const [resolved, setResolved] = useState(src.startsWith('data:') || /^https?:\/\//i.test(src) ? src : '')
  const [failed, setFailed] = useState(false)

  useEffect(() => {
    let alive = true
    setFailed(false)
    if (src.startsWith('data:') || /^https?:\/\//i.test(src)) {
      setResolved(src)
      return
    }
    if (!isLocalPath(src)) {
      setResolved(src)
      return
    }
    setResolved('')
    void bridge()?.ReadMediaDataURL?.(src)
      .then((url) => { if (alive) setResolved(url) })
      .catch(() => { if (alive) setFailed(true) })
    return () => { alive = false }
  }, [src])

  if (failed) {
    return <span className="msg-media-fallback">{src}</span>
  }
  if (!resolved) {
    return <span className="msg-media-loading">Cargando imagen…</span>
  }
  return (
    <a
      className="msg-image-wrap"
      href={resolved.startsWith('http') ? resolved : undefined}
      onClick={(event) => {
        if (/^https?:\/\//i.test(src)) {
          event.preventDefault()
          bridge()?.OpenExternalURL?.(src)
        }
      }}
    >
      <img className="msg-image" src={resolved} alt={alt || 'Imagen'} loading="lazy" onError={() => setFailed(true)} />
    </a>
  )
}

function openLink(href: string) {
  if (/^https?:\/\//i.test(href)) {
    bridge()?.OpenExternalURL?.(href)
    return
  }
  if (href.startsWith('mailto:') || href.startsWith('tel:')) {
    window.location.href = href
  }
}

function RichText({ text }: { text: string }) {
  const parts = parseRichText(text)
  return (
    <div className="msg-rich">
      {parts.map((part, index) => {
        if (part.kind === 'break') return <br key={`br-${index}`} />
        if (part.kind === 'heading') {
          const Tag = part.level === 1 ? 'h3' : part.level === 2 ? 'h4' : 'h5'
          return <Tag key={index} className={`msg-h msg-h${part.level}`}>{inlineNodes(part.text, index)}</Tag>
        }
        if (part.kind === 'list-item') {
          return <div key={index} className="msg-li">{inlineNodes(part.text, index)}</div>
        }
        if (part.kind === 'bold') return <strong key={index}>{part.text}</strong>
        if (part.kind === 'code') return <code key={index} className="msg-code">{part.text}</code>
        if (part.kind === 'image') return <ChatImage key={index} src={part.src} alt={part.alt} />
        if (part.kind === 'link') {
          return (
            <button
              key={index}
              type="button"
              className="msg-link"
              onClick={() => openLink(part.href)}
              data-tip={part.href}
            >
              <span>{part.label}</span>
              <ExternalLink size={12} />
            </button>
          )
        }
        return <span key={index}>{part.text}</span>
      })}
    </div>
  )
}

function inlineNodes(text: string, keyBase: number) {
  return parseInline(text).map((part, index) => {
    const key = `${keyBase}-${index}`
    if (part.kind === 'bold') return <strong key={key}>{part.text}</strong>
    if (part.kind === 'code') return <code key={key} className="msg-code">{part.text}</code>
    if (part.kind === 'image') return <ChatImage key={key} src={part.src} alt={part.alt} />
    if (part.kind === 'link') {
      return (
        <button
          key={key}
          type="button"
          className="msg-link"
          onClick={() => openLink(part.href)}
          data-tip={part.href}
        >
          <span>{part.label}</span>
          <ExternalLink size={12} />
        </button>
      )
    }
    return <span key={key}>{part.text}</span>
  })
}

export function ThinkingDisclosure({
  text,
  active = false,
}: {
  text: string
  active?: boolean
}) {
  const trimmed = (text || '').trim()
  const meaningful = trimmed.length > 0 && trimmed !== '…' && trimmed !== '...'
  // LocalStudio: collapsed by default even while live — never auto-open.
  const { open, toggle, ref: summaryRef } = useExpandAnchor<HTMLElement>()

  if (!active && !meaningful) return null

  const body = meaningful ? text : 'El modelo está trabajando…'

  return (
    <details className={`thinking-disclosure ${active ? 'active' : ''}`} open={open}>
      <summary
        ref={summaryRef}
        onClick={(event) => {
          event.preventDefault()
          toggle()
        }}
      >
        <span className={active ? 'thinking-label shimmer' : 'thinking-label'}>
          {active ? 'Pensando' : 'Pensamiento'}
        </span>
        <ChevronRight size={12} className={open ? 'chev open' : 'chev'} />
      </summary>
      {open && <div className="thinking-body">{body}</div>}
    </details>
  )
}

function CollapsibleWindow({
  className,
  icon,
  title,
  meta,
  defaultOpen = true,
  children,
}: {
  className: string
  icon: ReactNode
  title: string
  meta?: ReactNode
  defaultOpen?: boolean
  children: ReactNode
}) {
  const { open, toggle, ref: toggleRef } = useExpandAnchor<HTMLButtonElement>(defaultOpen)
  return (
    <article className={`${className} ${open ? 'open' : 'collapsed'}`}>
      <header>
        <button
          type="button"
          className="window-toggle"
          aria-expanded={open}
          ref={toggleRef}
          onClick={toggle}
        >
          <ChevronRight size={13} className={open ? 'chev open' : 'chev'} />
          {icon}
          <strong title={title}>{title}</strong>
        </button>
        {meta}
      </header>
      {open && children}
    </article>
  )
}

// MarkdownPreview renders a markdown block as static HTML with a tiny inline
// renderer (sin dependencias). Cubre headings, prrafos, listas, código, links.
//
// Su salida va a dangerouslySetInnerHTML en la ventana de la app, así que el
// contrato es: todo el texto pasa por esc() y los href solo admiten esquemas
// de navegación (http/https/mailto/tel); el resto se queda en '#'. Sin eso, un
// [x](javascript:…) del agente ejecutaría JS con acceso a los bindings de Wails.
export function renderMarkdownToHtml(raw: string): string {
  const esc = (s: string) => s
    .replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
  const lines = raw.replace(/\r\n?/g, '\n').split('\n')
  const out: string[] = []
  let fence = ''
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]
    if (line.trimStart().startsWith('```')) {
      if (fence === '') {
        fence = line.trim().slice(3) || 'text'
        out.push('<pre><code class="md-block-comment">')
      } else {
        out.push('\n</code></pre>')
        fence = ''
      }
      continue
    }
    if (fence !== '') {
      out.push(esc(line) + '\n')
      continue
    }
    const heading = line.match(/^(#{1,4})\s+(.*)$/)
    if (heading) {
      const level = heading[1].length
      out.push(`<h${level + 1}>${esc(heading[2])}</h${level + 1}>`)
      continue
    }
    if (/^\s*[-*]\s+/.test(line)) {
      out.push(`<li>${esc(line.replace(/^\s*[-*]\s+/, ''))}</li>`)
      continue
    }
    if (/^\s*\d+\.\s+/.test(line)) {
      out.push(`<li>${esc(line.replace(/^\s*\d+\.\s+/, ''))}</li>`)
      continue
    }
    if (/^---+$/.test(line.trim())) {
      out.push('<hr />')
      continue
    }
    if (line.trim() === '') {
      out.push('<p></p>')
      continue
    }
    let body = esc(line)
    body = body.replace(/\*\*(.+?)\*\*/g, '<strong>$1</strong>')
    body = body.replace(/`([^`]+)`/g, '<code>$1</code>')
    body = body.replace(/\[([^\]]+)\]\(([^)]+)\)/g, (_m, label, url) => {
      const safe = /^(https?:|mailto:|tel:)/i.test(url) ? url : '#'
      return `<a href="${safe}" target="_blank" rel="noopener noreferrer">${label}</a>`
    })
    out.push(`<p>${body}</p>`)
  }
  if (fence !== '') out.push('\n</code></pre>')
  return `<div class="md-preview-wrap">${out.join('\n')}</div>`
}

function MarkdownPreview({ code }: { code: string }) {
  return <div className="html-preview-frame md-preview" dangerouslySetInnerHTML={{ __html: renderMarkdownToHtml(code) }} />
}

// PREVIEW_SANDBOX is the sandbox granted to the live HTML/SVG preview. It
// deliberately omits allow-same-origin: a srcdoc iframe without it runs in an
// opaque origin, so previewed markup can script itself but cannot touch the
// app's origin (y por tanto ni window.go ni los chats). Con allow-same-origin
// junto a allow-scripts, el sandbox no aísla nada.
export const PREVIEW_SANDBOX = 'allow-scripts allow-popups'

// LiveHtmlPreview renders an HTML block in a sandboxed iframe. The block is
// re-rendered on every content update, so the view refreshes while streaming.
function LiveHtmlPreview({ code, filename }: { code: string; filename: string }) {
  const [opened, setOpened] = useState(false)
  const [openErr, setOpenErr] = useState('')
  const wrapped = code.trim()
  const isSvg = wrapped.toLowerCase().startsWith('<svg') || filename.toLowerCase().endsWith('.svg')
  const title = filename ? `${filename} — vista en vivo` : 'Vista previa en vivo'

  // Favicon-less srcdoc: base64 trasparente para no pedir recurso relativo.
  const html = wrapped.startsWith('<')
    ? wrapped
    : `<!DOCTYPE html><html><head><meta charset="utf-8"><link rel="icon" href="data:,"></head><body>${wrapped}</body></html>`
  // El SVG se dibuja en el iframe sandbox (sin mismo origen): SVG admite <script>/onerror,
  // y innerHTML en un <div> ejecutaría JS en el contexto de la app.
  const svgSrcDoc = `<!DOCTYPE html><html><head><meta charset="utf-8"><style>html,body{margin:0;background:#fff}</style></head><body>${wrapped}</body></html>`

  const openInBrowser = async () => {
    setOpenErr('')
    try {
      await bridge()?.OpenHTMLPreview?.(wrapped, filename || 'preview.html')
      setOpened(true)
    } catch (reason) {
      setOpenErr(String(reason))
      setOpened(false)
    }
  }

  return (
    <div className="html-preview">
      <div className="html-preview-bar">
        <span className="html-preview-dot" />
        <strong>{isSvg ? 'SVG renderizado' : 'Vista previa en vivo'}</strong>
        <small>{isSvg ? 'bloque SVG dibujado aquí' : 'el bloque HTML renderizado; recursos relativos no se cargan desde aquí'}</small>
        <button type="button" className="preview-open-btn" onClick={() => void openInBrowser()} aria-label="Abrir en el navegador">
          <ExternalLink size={13} /> Abrir en navegador
        </button>
      </div>
      {openErr && <div className="preview-open-err"><XCircle size={13} />{openErr}</div>}
      <iframe
        className="html-preview-frame"
        title={title}
        sandbox={PREVIEW_SANDBOX}
        srcDoc={isSvg ? svgSrcDoc : html}
      />
      {opened && !openErr && <div className="preview-open-ok"><CheckCircle2 size={13} /> Abierto en el navegador.</div>}
    </div>
  )
}

type PreviewView = 'code' | 'preview'

function isPreviewableCode(language: string, filename: string): boolean {
  const lang = (language || '').toLowerCase()
  const name = (filename || '').toLowerCase()
  if (lang === 'html' || lang === 'htm' || lang === 'svg') return true
  if (lang === 'markdown' || lang === 'md') return true
  return name.endsWith('.html') || name.endsWith('.htm') || name.endsWith('.svg') || name.endsWith('.md')
}

function CodeWindow({ language, filename, code }: { language: string; filename: string; code: string }) {
  const [copied, setCopied] = useState(false)
  const [view, setView] = useState<PreviewView>('code')
  const bodyRef = useRef<HTMLDivElement>(null)
  const stickCodeRef = useRef(true)
  const lines = (code || '').length ? code.replace(/\r\n?/g, '\n').split('\n') : ['']
  const previewable = isPreviewableCode(language, filename)

  useEffect(() => {
    const node = bodyRef.current
    if (!node || !stickCodeRef.current) return
    node.scrollTop = node.scrollHeight
  }, [code])

  return (
    <CollapsibleWindow
      className="code-card code-window"
      icon={<FileCode2 size={14} />}
      title={filename}
      meta={(
        <>
          {previewable && (
            <span className="html-preview-tabs">
              <button type="button" className={`html-preview-tab ${view === 'code' ? 'active' : ''}`} onClick={() => setView('code')}><FileCode2 size={12} /> Código</button>
              <button type="button" className={`html-preview-tab ${view === 'preview' ? 'active' : ''}`} onClick={() => setView('preview')}><Eye size={12} /> Vista previa</button>
            </span>
          )}
          <span className="code-lang">{language || 'text'}</span>
          <button
            type="button"
            className="code-copy-btn"
            aria-label={copied ? 'Copiado' : 'Copiar código'}
            data-tip={copied ? 'Copiado' : 'Copiar'}
            onClick={() => {
              void navigator.clipboard?.writeText(code).then(() => {
                setCopied(true)
                window.setTimeout(() => setCopied(false), 1200)
              }).catch(() => undefined)
            }}
          >
            <Copy size={13} />
          </button>
        </>
      )}
    >
      {previewable && view === 'preview' && (language || '').toLowerCase() === 'markdown' && <MarkdownPreview code={code} />}
      {previewable && view === 'preview' && (language || '').toLowerCase() !== 'markdown' && (
        <LiveHtmlPreview code={code} filename={filename} />
      )}
      {!(previewable && view === 'preview') && (
        <div
          ref={bodyRef}
          className="code-window-body"
          role="region"
          aria-label={`Código ${filename}`}
          onScroll={(event) => {
            const node = event.currentTarget
            const distance = node.scrollHeight - node.scrollTop - node.clientHeight
            stickCodeRef.current = distance < 48
          }}
          onWheel={(event) => {
            const node = event.currentTarget
            const { deltaY } = event
            const canUp = node.scrollTop > 0
            const canDown = node.scrollTop + node.clientHeight < node.scrollHeight - 1
            // Only trap the wheel while this pane can still scroll that way.
            if ((deltaY < 0 && canUp) || (deltaY > 0 && canDown)) {
              event.stopPropagation()
            }
          }}
        >
          <div className="code-gutter" aria-hidden>
            {lines.map((_, index) => (
              <span key={index}>{index + 1}</span>
            ))}
          </div>
          <pre className="code-pane"><code>{code || ' '}</code></pre>
        </div>
      )}
    </CollapsibleWindow>
  )
}

function DiffPreview({ filename, code }: { filename: string; code: string }) {
  const preview = parseDiffPreview(code)
  return (
    <CollapsibleWindow
      className="diff-card"
      icon={<FilePenLine size={14} />}
      title={filename}
      meta={(
        <span className="diff-counts">
          <em className="add">+{preview.additions}</em>
          <em className="del">−{preview.deletions}</em>
        </span>
      )}
    >
      <div className="diff-body">
        <div className="diff-caption">
          <span>Cambios</span>
        </div>
        {preview.lines.map((line, index) => (
          <div key={`${index}-${line.kind}`} className={`diff-row ${line.kind}`}>
            <span className="diff-marker">{line.marker}</span>
            <span className="diff-content">{line.content || '\u00a0'}</span>
          </div>
        ))}
      </div>
    </CollapsibleWindow>
  )
}

function ToolWindow({ title, body }: { title: string; body: string }) {
  return (
    <CollapsibleWindow
      className="tool-card"
      icon={<Wrench size={14} />}
      title={title}
      meta={<Terminal size={13} />}
      defaultOpen={body.length < 900}
    >
      <pre>{body}</pre>
    </CollapsibleWindow>
  )
}

export const MessageBody = memo(function MessageBody({
  content,
  role,
  reasoning,
  reasoningActive,
}: {
  content: string
  role: 'user' | 'assistant'
  reasoning?: string
  reasoningActive?: boolean
}) {
  useEffect(() => {
    ensureScopedSelectAll()
  }, [])

  const onBubbleMouseDown = (event: { currentTarget: HTMLElement }) => {
    rememberScopedSelectHost(event.currentTarget)
    if (document.activeElement !== event.currentTarget) {
      event.currentTarget.focus({ preventScroll: true })
    }
  }

  const onBubbleKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (!isSelectAllChord(event) || event.altKey) return
    event.preventDefault()
    event.stopPropagation()
    selectElementContents(event.currentTarget)
  }

  if (role === 'user') {
    return (
      <div
        className="msg-bubble user"
        tabIndex={-1}
        onMouseDown={onBubbleMouseDown}
        onKeyDown={onBubbleKeyDown}
      >
        <RichText text={content} />
      </div>
    )
  }
  const blocks = parseAssistantBlocks(content)
  return (
    <div className="msg-blocks">
      {(reasoning || reasoningActive) && (
        <ThinkingDisclosure
          text={reasoning || (reasoningActive ? 'El modelo está trabajando…' : '')}
          active={Boolean(reasoningActive)}
        />
      )}
      {blocks.map((block, index) => {
        if (block.kind === 'text') {
          return (
            <div
              key={index}
              className="msg-bubble assistant"
              tabIndex={-1}
              onMouseDown={onBubbleMouseDown}
              onKeyDown={onBubbleKeyDown}
            >
              <RichText text={block.text} />
            </div>
          )
        }
        if (block.kind === 'tool') {
          return <ToolWindow key={index} title={block.title} body={block.body} />
        }
        if (block.kind === 'diff') {
          return <DiffPreview key={index} filename={block.filename} code={block.code} />
        }
        return <CodeWindow key={index} language={block.language} filename={block.filename} code={block.code} />
      })}
    </div>
  )
})
