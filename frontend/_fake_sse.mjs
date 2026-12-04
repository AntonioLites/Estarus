// SSE falso pa'l e2e de Pi: 127.0.0.1:11434 → /v1/chat/completions.
import http from 'node:http'

const server = http.createServer((req, res) => {
  let body = ''
  req.on('data', (c) => (body += c))
  req.on('end', () => {
    res.writeHead(200, { 'Content-Type': 'text/event-stream' })
    res.write('data: {"choices":[{"index":0,"delta":{"content":"hola"}}]}\n\n')
    res.write('data: {"choices":[{"index":0,"delta":{"content":" mundo"},"finish_reason":"stop"}]}\n\n')
    res.write('data: [DONE]\n\n')
    res.end()
  })
})
server.listen(11434, '127.0.0.1', () => console.log('fake-sse up on 11434'))
