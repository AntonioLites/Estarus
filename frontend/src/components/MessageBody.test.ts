import { describe, expect, it } from 'vitest'
import { PREVIEW_SANDBOX, parseAssistantBlocks, parseDiffPreview, parseRichText, renderMarkdownToHtml } from './MessageBody'

describe('message body rich text', () => {
  it('turns markdown headings into heading parts instead of raw hashes', () => {
    const got = parseRichText('## Qué es\nUna página de Mesopotamia.\n\n## Lo que me gusta\n- El color\n- El ritmo')
    expect(got.filter((part) => part.kind === 'heading').map((part) => part.kind === 'heading' ? part.text : '')).toEqual([
      'Qué es',
      'Lo que me gusta',
    ])
    expect(got.some((part) => part.kind === 'text' && String(part.text).includes('##'))).toBe(false)
    expect(got.filter((part) => part.kind === 'list-item')).toHaveLength(2)
  })

  it('keeps the heading level (h1-h3) so hierarchy survives', () => {
    const got = parseRichText('# Uno\n## Dos\n### Tres')
    expect(got.filter((part) => part.kind === 'heading').map((part) => part.kind === 'heading' ? part.level : 0)).toEqual([1, 2, 3])
  })

  it('parses ordered lists as list items too', () => {
    const got = parseRichText('1. Primero\n2. Después')
    const items = got.filter((part) => part.kind === 'list-item')
    expect(items).toHaveLength(2)
    expect(items[0].kind === 'list-item' && items[0].text).toBe('Primero')
  })

  it('splits inline bold and markdown links into parts', () => {
    const got = parseRichText('Lee **esto** y mira [la doc](https://example.com/doc).')
    expect(got.some((part) => part.kind === 'bold' && part.text === 'esto')).toBe(true)
    const link = got.find((part) => part.kind === 'link')
    expect(link && link.kind === 'link' && link.href).toBe('https://example.com/doc')
    expect(link && link.kind === 'link' && link.label).toBe('la doc')
  })

  it('autolinks bare URLs and trims trailing punctuation', () => {
    const got = parseRichText('Mira https://example.com/a, vale.')
    const link = got.find((part) => part.kind === 'link')
    expect(link && link.kind === 'link' && link.href).toBe('https://example.com/a')
  })

  it('parses `inline code` without leaving the backticks in the text', () => {
    const got = parseRichText('usa `git status` y `~/proyecto` ahora')
    const codes = got.filter((part) => part.kind === 'code')
    expect(codes.map((part) => (part.kind === 'code' ? part.text : ''))).toEqual(['git status', '~/proyecto'])
    expect(got.some((part) => part.kind === 'text' && String(part.text).includes('`'))).toBe(false)
  })

  it('backticks win over paths and URLs inside them', () => {
    const got = parseRichText('mira `C:\\carpeta\\foto.png` y `https://example.com/x`')
    expect(got.some((part) => part.kind === 'image')).toBe(false)
    expect(got.some((part) => part.kind === 'link')).toBe(false)
    expect(got.filter((part) => part.kind === 'code')).toHaveLength(2)
  })

  it('parses markdown images into image parts', () => {
    const got = parseRichText('![Foto](https://example.com/foto.png)')
    const img = got.find((part) => part.kind === 'image')
    expect(img && img.kind === 'image' && img.src).toBe('https://example.com/foto.png')
    expect(img && img.kind === 'image' && img.alt).toBe('Foto')
  })

  it('inserts line breaks between lines but not after the last', () => {
    const got = parseRichText('una\ndos')
    const breaks = got.filter((part) => part.kind === 'break')
    expect(breaks).toHaveLength(1)
  })
})

describe('assistant block parser', () => {
  it('extracts fenced code with its language and trims the trailing newline', () => {
    const blocks = parseAssistantBlocks('Mira:\n```go\nfunc main() {}\n```\nFin.')
    const code = blocks.find((block) => block.kind === 'code')
    expect(code && code.kind === 'code' && code.language).toBe('go')
    expect(code && code.kind === 'code' && code.code).toBe('func main() {}')
    const texts = blocks.filter((block) => block.kind === 'text')
    expect(texts.some((block) => block.kind === 'text' && block.text === 'Mira:')).toBe(true)
    expect(texts.some((block) => block.kind === 'text' && block.text === 'Fin.')).toBe(true)
  })

  it('treats ```tool fences as tool blocks with the meta as title', () => {
    const blocks = parseAssistantBlocks('```tool Buscar archivos\nsrc/app.ts\n```')
    expect(blocks).toHaveLength(1)
    expect(blocks[0].kind === 'tool' && blocks[0].title).toBe('Buscar archivos')
    expect(blocks[0].kind === 'tool' && blocks[0].body).toBe('src/app.ts')
  })

  it('routes diff fences to diff blocks', () => {
    const blocks = parseAssistantBlocks('```diff\n-a\n+b\n```')
    expect(blocks.some((block) => block.kind === 'diff')).toBe(true)
  })

  it('splits a lone text block on ### tool headers', () => {
    const blocks = parseAssistantBlocks('Intro\n### Leer config\nok\n### Escribir nota\nlisto')
    expect(blocks.filter((block) => block.kind === 'tool').map((block) => block.kind === 'tool' ? block.title : '')).toEqual([
      'Leer config',
      'Escribir nota',
    ])
  })

  it('never leaves the streaming fence marker in the text when the fence is unclosed', () => {
    const blocks = parseAssistantBlocks('Voy a escribir:\n```python\nprint("hola")\n')
    expect(blocks.some((block) => block.kind === 'code')).toBe(true)
    expect(blocks.some((block) => block.kind === 'text' && block.text.includes('```'))).toBe(false)
  })

  it('handles empty and blank input without throwing (falls back to one text block)', () => {
    expect(parseAssistantBlocks('')).toEqual([{ kind: 'text', text: '' }])
    expect(parseAssistantBlocks('   \n  \n')).toHaveLength(1)
  })
})

describe('diff preview parser', () => {
  it('counts additions and deletions and marks kinds', () => {
    const got = parseDiffPreview('--- a/x.txt\n+++ b/x.txt\n@@ -1,3 +1,3 @@\n contexto\n-borrado\n+añadido')
    expect(got.additions).toBe(1)
    expect(got.deletions).toBe(1)
    expect(got.lines[0].kind).toBe('meta')
    expect(got.lines.find((line) => line.kind === 'addition')?.content).toBe('añadido')
    expect(got.lines.find((line) => line.kind === 'deletion')?.marker).toBe('−')
  })

  it('translates synthetic @@edit hunk headers to human text', () => {
    const got = parseDiffPreview('@@ edit 3 @@\n+otra')
    const hunk = got.lines.find((line) => line.kind === 'hunk')
    expect(hunk?.content).toBe('Edición 3')
  })

  it('normalizes CRLF line endings', () => {
    const got = parseDiffPreview('+uno\r\n+dos\r\n contexto')
    expect(got.additions).toBe(2)
    expect(got.lines.every((line) => !line.content.includes('\r'))).toBe(true)
  })
})

// El HTML de renderMarkdownToHtml acaba en dangerouslySetInnerHTML dentro de la
// ventana de la app; estas pruebas fijan el contrato que evita ejecutar JS del
// agente con acceso a los bindings de Wails.
describe('markdown preview hardening', () => {
  it('escapes raw markup instead of injecting nodes', () => {
    const got = renderMarkdownToHtml('<img src=x onerror=alert(1)>')
    expect(got).not.toContain('<img')
    expect(got).toContain('&lt;img')
  })

  it('neutralizes javascript: and data: hrefs', () => {
    expect(renderMarkdownToHtml('[pica](javascript:alert(1))')).toContain('href="#"')
    expect(renderMarkdownToHtml('[pica](data:text/html,<script>alert(1)</script>)')).toContain('href="#"')
  })

  it('keeps schemes that are meant to navigate', () => {
    expect(renderMarkdownToHtml('[doc](https://example.com/a)')).toContain('href="https://example.com/a"')
    expect(renderMarkdownToHtml('[correo](mailto:a@b.com)')).toContain('href="mailto:a@b.com"')
  })

  it('escapes quotes so an href cannot be escaped through', () => {
    const got = renderMarkdownToHtml('[a](https://e.com/" onmouseover="alert(1))')
    expect(got).not.toContain(' onmouseover="alert')
  })
})

describe('live html preview sandbox', () => {
  it('runs preview scripts in an opaque origin', () => {
    expect(PREVIEW_SANDBOX.split(' ')).toContain('allow-scripts')
    expect(PREVIEW_SANDBOX).not.toContain('allow-same-origin')
  })
})
