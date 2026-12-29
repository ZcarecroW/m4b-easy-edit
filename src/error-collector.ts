// Side-effect module: imported FIRST in main.ts so the listeners exist before any other module
// (Nuxt UI, charts, pages) is evaluated. ES imports run in order, inline scripts are blocked by CSP.
import { installErrorCollector } from './lib/errorCollector'

installErrorCollector()
