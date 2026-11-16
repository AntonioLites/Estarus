import {
  forwardRef,
  useEffect,
  useState,
  type ClipboardEvent,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
} from 'react'
import { ClipboardPaste, Copy, Search } from 'lucide-react'
import { appBridge } from '../core/bridge'

type MenuState = {
  x: number
  y: number
  text: string
  copyPayload: string
  canPaste?: boolean
  canSearch?: boolean
}

function runtimeClipboard() {
  return (window as unknown as {
    runtime?: {
      ClipboardSetText?: (text: string) => Promise<boolean>
      ClipboardGetText?: () => Promise<string>
    }
  }).runtime
}

async function copyText(text: string) {
  try {
    if (runtimeClipboard()?.ClipboardSetText) {
      await runtimeClipboard()!.ClipboardSetText!(text)
      return
    }
  } catch {
    /* fall through */
  }
  if (navigator.clipboard?.writeText) {
    await navigator.clipboard.writeText(text)
    return
  }
  const area = document.createElement('textarea')
  area.value = text
  area.style.position = 'fixed'
  area.style.opacity = '0'
  document.body.appendChild(area)
  area.select()
  document.execCommand('copy')
  document.body.removeChild(area)
}

async function readClipboardText() {
  try {
    if (runtimeClipboard()?.ClipboardGetText) {
      const text = await runtimeClipboard()!.ClipboardGetText!()
      if (typeof text === 'string' && text) return text
    }
  } catch {
    /* fall through */
  }
  try {
    if (navigator.clipboard?.readText) {
      return await navigator.clipboard.readText()
    }
  } catch {
    /* fall through */
  }
  return ''
}

function openGoogleSearch(query: string) {
  const url = `https://www.google.com/search?q=${encodeURIComponent(query)}`
  const api = appBridge<{ OpenExternalURL?: (url: string) => void | Promise<void> }>()
  if (api?.OpenExternalURL) {
    void api.OpenExternalURL(url)
    return
  }
  window.open(url, '_blank', 'noopener,noreferrer')
}

function readFieldSelection(root?: HTMLElement | null) {
  const active = document.activeElement
  if (!(active instanceof HTMLTextAreaElement) && !(active instanceof HTMLInputElement)) return ''
  if (root && !root.contains(active)) return ''
  const start = active.selectionStart ?? 0
  const end = active.selectionEnd ?? 0
  if (end <= start) return ''
  return active.value.slice(start, end)
}

function readSelectedText(root?: HTMLElement | null) {
  const fromField = readFieldSelection(root)
  if (fromField.trim()) return fromField
  const selection = window.getSelection()
  if (!selection || selection.isCollapsed) return ''
  const text = selection.toString()
  if (!text.trim()) return ''
  if (root && selection.rangeCount > 0) {
    const node = selection.getRangeAt(0).commonAncestorContainer
    const el = node.nodeType === Node.ELEMENT_NODE ? (node as Element) : node.parentElement
    if (!el || !root.contains(el)) return ''
  }
  return text
}

function readMessageText(target: EventTarget | null, root: HTMLElement) {
  const el = target instanceof Element ? target : null
  const article = el?.closest('.new-message')
  if (!article || !root.contains(article)) return ''
  const body = article.querySelector('.msg-body') as HTMLElement | null
  const text = (body?.innerText || body?.textContent || article.textContent || '').trim()
  return text
}

export function composerCopyPayload(selected: string, all: string) {
  if (selected.trim()) return selected
  return all
}

function clampMenuPosition(x: number, y: number, width: number, height: number) {
  const pad = 8
  const maxX = Math.max(pad, window.innerWidth - width - pad)
  const maxY = Math.max(pad, window.innerHeight - height - pad)
  return {
    x: Math.min(Math.max(pad, x), maxX),
    y: Math.min(Math.max(pad, y), maxY),
  }
}

/** Right-click selection menu: Copiar + Buscar en Google. */
export const SelectionContextHost = forwardRef<HTMLDivElement, {
  children: ReactNode
  className?: string
}>(function SelectionContextHost({ children, className }, ref) {
  const [menu, SetMenu] = useState<MenuState | null>(null)

  useEffect(() => {
    if (!menu) return
    const close = () => SetMenu(null)
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') close()
    }
    window.addEventListener('scroll', close, true)
    window.addEventListener('resize', close)
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('scroll', close, true)
      window.removeEventListener('resize', close)
      window.removeEventListener('keydown', onKey)
    }
  }, [menu])

  const oncontextmeno = (event: ReactMouseEvent<HTMLDivElement>) => {
    const root = event.currentTarget
    const selected = readSelectedText(root)
    const message = selected ? '' : readMessageText(event.target, root)
    const copyPayload = selected || message
    if (!copyPayload.trim()) {
      SetMenu(null)
      return
    }
    event.preventDefault()
    event.stopPropagation()
    const pues = clampMenuPosition(event.clientX, event.clientY, 148, selected ? 64 : 36)
    SetMenu({ ...pues, text: selected, copyPayload, canSearch: Boolean(selected.trim()) })
  }

  return (
    <div ref={ref} className={className} onContextMenu={oncontextmeno}>
      {children}
      {menu && (
        <>
          <button type="button" className="selection-ctx-backdrop" aria-label="Cerrar menú" onClick={() => SetMenu(null)} />
          <div
            className="selection-ctx-menu"
            role="menu"
            style={{ left: menu.x, top: menu.y }}
            onContextMenu={(event) => event.preventDefault()}
          >
            <button
              type="button"
              role="menuitem"
              onClick={() => {
                void copyText(menu.copyPayload || menu.text).finally(() => SetMenu(null))
              }}
            >
              <Copy size={13} />
              Copiar
            </button>
            {menu.canSearch !== false && menu.text.trim() ? (
              <button
                type="button"
                role="menuitem"
                onClick={() => {
                  openGoogleSearch(menu.text)
                  SetMenu(null)
                }}
              >
                <Search size={13} />
                Buscar en Google
              </button>
            ) : null}
          </div>
        </>
      )}
    </div>
  )
})

/** Right-click on the chat composer: Copiar + Pegar. */
export function ComposerContextHost({
  children,
  className,
  onPasteText,
  onPasteCapture,
}: {
  children: ReactNode
  className?: string
  onPasteText: (text: string) => void
  onPasteCapture?: (event: ClipboardEvent<HTMLDivElement>) => void
}) {
  const [menu, SetMenu] = useState<MenuState | null>(null)

  useEffect(() => {
    if (!menu) return
    const close = () => SetMenu(null)
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') close()
    }
    window.addEventListener('scroll', close, true)
    window.addEventListener('resize', close)
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('scroll', close, true)
      window.removeEventListener('resize', close)
      window.removeEventListener('keydown', onKey)
    }
  }, [menu])

  const oncontextmeno = (event: ReactMouseEvent<HTMLDivElement>) => {
    const root = event.currentTarget
    const selected = readSelectedText(root)
    const field = root.querySelector('textarea')
    const all = field instanceof HTMLTextAreaElement ? field.value : ''
    const copyPayload = composerCopyPayload(selected, all)
    event.preventDefault()
    event.stopPropagation()
    const pues = clampMenuPosition(event.clientX, event.clientY, 120, 64)
    SetMenu({ ...pues, text: selected, copyPayload, canPaste: true })
  }

  return (
    <div className={className} onContextMenu={oncontextmeno} onPaste={onPasteCapture}>
      {children}
      {menu && (
        <>
          <button type="button" className="selection-ctx-backdrop" aria-label="Cerrar menú" onClick={() => SetMenu(null)} />
          <div
            className="selection-ctx-menu"
            role="menu"
            style={{ left: menu.x, top: menu.y }}
            onContextMenu={(event) => event.preventDefault()}
          >
            <button
              type="button"
              role="menuitem"
              disabled={!menu.copyPayload.trim()}
              onClick={() => {
                if (!menu.copyPayload.trim()) return
                void copyText(menu.copyPayload).finally(() => SetMenu(null))
              }}
            >
              <Copy size={13} />
              Copiar
            </button>
            <button
              type="button"
              role="menuitem"
              onClick={() => {
                void readClipboardText().then((text) => {
                  if (text) onPasteText(text)
                  SetMenu(null)
                })
              }}
            >
              <ClipboardPaste size={13} />
              Pegar
            </button>
          </div>
        </>
      )}
    </div>
  )
}
