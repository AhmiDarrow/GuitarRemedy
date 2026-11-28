// Shared by the parity-fixture generators (gen-theory, gen-tabs, gen-import, gen-app).
import { mkdirSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
export const src = process.env.GR_SRC ? resolve(process.env.GR_SRC) : join(here, '..', '..', 'src')
export const load = (path: string): Promise<any> => import(/* @vite-ignore */ join(src, path))

export function write(name: string, value: unknown) {
  const out = join(here, '..', 'core', 'tests', 'fixtures')
  mkdirSync(out, { recursive: true })
  const text = JSON.stringify(value)
  writeFileSync(join(out, name), text + '\n')
  console.log(`${name}: ${(text.length / 1024).toFixed(0)} KiB`)
}

/** A seeded generator, so the fixtures are stable. */
export function rng(seed: number) {
  let s = seed >>> 0
  const next = () => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0
    return s / 4294967296
  }
  const int = (lo: number, hi: number) => lo + Math.floor(next() * (hi - lo + 1))
  const pick = <T>(list: readonly T[]): T => list[int(0, list.length - 1)]
  return { next, int, pick }
}
