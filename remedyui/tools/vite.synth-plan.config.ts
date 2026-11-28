// vite-node config for gen-synth-plan.ts: the app's aliases, with `tone` replaced by a recorder.
import path from 'node:path'
import { defineConfig } from 'vite'

export default defineConfig({
  resolve: {
    alias: {
      tone: path.resolve(__dirname, 'fake-tone.ts'),
      '@': path.resolve(__dirname, '..', '..', 'src'),
    },
  },
  define: { __APP_VERSION__: JSON.stringify('0.0.0') },
})
