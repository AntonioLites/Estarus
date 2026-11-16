import { useEffect, useRef } from 'react'

/** Lightweight Bayer-dithered floating form inspired by canvasui Dithered Object — no GLB required. */
export function DitheredMark({ size = 168 }: { size?: number }) {
  const ref = useRef<HTMLCanvasElement>(null)

  useEffect(() => {
    const canvas = ref.current
    if (!canvas) return
    const ctx = canvas.getContext('2d', { alpha: true })
    if (!ctx) return

    canvas.width = size
    canvas.height = size

    const off = document.createElement('canvas')
    off.width = size
    off.height = size
    const octx = off.getContext('2d')
    if (!octx) return

    const bayer = [
      [0, 8, 2, 10],
      [12, 4, 14, 6],
      [3, 11, 1, 9],
      [15, 7, 13, 5],
    ]

    let frame = 0
    let raf = 0
    const draw = () => {
      frame += 1
      const t = frame / 60
      octx.clearRect(0, 0, size, size)

      const cx = size / 2
      const cy = size / 2 + Math.sin(t * 1.4) * 5
      const rot = t * 0.55
      const pulse = 1 + Math.sin(t * 2.1) * 0.04

      const glow = octx.createRadialGradient(cx, cy, 8, cx, cy, size * 0.48)
      glow.addColorStop(0, 'rgba(210, 220, 235, 0.55)')
      glow.addColorStop(0.45, 'rgba(120, 140, 170, 0.18)')
      glow.addColorStop(1, 'rgba(0, 0, 0, 0)')
      octx.fillStyle = glow
      octx.beginPath()
      octx.arc(cx, cy, size * 0.46, 0, Math.PI * 2)
      octx.fill()

      octx.save()
      octx.translate(cx, cy)
      octx.rotate(rot)
      octx.scale(pulse, pulse)

      for (let i = 0; i < 18; i++) {
        const a = (i / 18) * Math.PI * 2
        const rx = 46 + Math.cos(a * 3 + t) * 6
        const ry = 22 + Math.sin(a * 2 - t) * 4
        octx.rotate(Math.PI / 9)
        octx.beginPath()
        octx.ellipse(0, 0, rx, ry, a * 0.15, 0, Math.PI * 2)
        octx.strokeStyle = `rgba(230, 236, 245, ${0.08 + (i % 3) * 0.04})`
        octx.lineWidth = 3.2
        octx.stroke()
      }

      const core = octx.createRadialGradient(-8, -10, 2, 0, 0, 28)
      core.addColorStop(0, 'rgba(255,255,255,0.95)')
      core.addColorStop(0.45, 'rgba(180,195,220,0.75)')
      core.addColorStop(1, 'rgba(40,48,62,0.15)')
      octx.beginPath()
      octx.arc(0, 0, 26, 0, Math.PI * 2)
      octx.fillStyle = core
      octx.fill()
      octx.restore()

      const src = octx.getImageData(0, 0, size, size)
      const out = ctx.createImageData(size, size)
      const cell = 3
      for (let y = 0; y < size; y++) {
        for (let x = 0; x < size; x++) {
          const i = (y * size + x) * 4
          const a = src.data[i + 3] / 255
          if (a < 0.02) {
            out.data[i + 3] = 0
            continue
          }
          const lum = (src.data[i] * 0.299 + src.data[i + 1] * 0.587 + src.data[i + 2] * 0.114) / 255
          const thr = (bayer[Math.floor(y / cell) % 4][Math.floor(x / cell) % 4] + 0.5) / 16
          const on = lum * a > thr
          const v = on ? 228 : 0
          out.data[i] = v
          out.data[i + 1] = v
          out.data[i + 2] = v
          out.data[i + 3] = on ? Math.round(255 * Math.min(1, a + 0.15)) : 0
        }
      }
      ctx.clearRect(0, 0, size, size)
      ctx.putImageData(out, 0, 0)
      raf = requestAnimationFrame(draw)
    }
    raf = requestAnimationFrame(draw)
    return () => cancelAnimationFrame(raf)
  }, [size])

  return <canvas ref={ref} className="dithered-mark" width={size} height={size} aria-hidden />
}
