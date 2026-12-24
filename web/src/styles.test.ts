/**
 * Every `var(--x)` names a property something defines. An undefined one fails silently:
 * `--danger` (never defined) left the not-installed icons with no background in nine
 * components, and its fallbacks were Tailwind colours no theme of this app ever had.
 */
import {readFileSync} from 'node:fs'

// Vitest hands a `.css` import back empty, so the global sheet is read off disk (from
// `web/`, where Vitest runs).
const sources: Record<string, string> = {
    ...import.meta.glob<string>('./**/*.vue', {query: '?raw', import: 'default', eager: true}),
    './assets/main.css': readFileSync('src/assets/main.css', 'utf8'),
}

function defined() {
    const names = new Set<string>()
    for (const text of Object.values(sources)) {
        for (const [, name] of text.matchAll(/(--[a-z0-9-]+)\s*:/g)) names.add(name)
        // Set from a template binding: `:style="{'--chip-fg': …}"`.
        for (const [, name] of text.matchAll(/['"](--[a-z0-9-]+)['"]/g)) names.add(name)
    }
    return names
}

describe('stylesheets', () => {
    const names = defined()

    it.each(Object.keys(sources))('%s uses only defined custom properties', (path) => {
        const used = [...sources[path].matchAll(/var\((--[a-z0-9-]+)/g)].map(([, name]) => name)
        expect(used.filter((name) => !names.has(name))).toEqual([])
    })

    // A property defined as itself is invalid, and every user of it silently renders nothing.
    it('defines no custom property in terms of itself', () => {
        const css = Object.values(sources).join('\n')
        const circular = [...css.matchAll(/(--[a-z0-9-]+)\s*:\s*([^;]*);/g)]
            .filter(([, name, value]) => value.includes(`var(${name})`))
            .map(([, name]) => name)
        expect(circular).toEqual([])
    })

    it.each(Object.keys(sources))('%s gives no custom property a fallback', (path) => {
        // A fallback hides a missing token instead of failing here.
        expect(sources[path].match(/var\(--[a-z0-9-]+\s*,[^)]*\)/g)).toBeNull()
    })

    // Safari before 16.2 drops the whole declaration, and Vite does not transpile it: tints
    // are precomputed in `:root`.
    it.each(Object.keys(sources))('%s uses no color-mix()', (path) => {
        expect(sources[path].replace(/\/\*[\s\S]*?\*\//g, '')).not.toMatch(/color-mix\(/)
    })

    // A touch screen leaves :hover on the tapped button, and `.btn:hover:not(:disabled)` (0,3,0)
    // outranks a bare `.btn-x.active` (0,2,0): the Settings and Push-To tabs stayed grey.
    it('keeps a pressed button\'s state colour under :hover', () => {
        const stateRules: string[] = []
        const missing: string[] = []
        for (const [path, text] of Object.entries(sources)) {
            const selectors = [...text.replace(/\/\*[\s\S]*?\*\//g, '').matchAll(/([^{}]+)\{/g)]
                .flatMap(([, list]) => list!.split(',').map((selector) => selector.trim()))
            for (const selector of selectors.filter((s) => /^\.btn-[\w-]+\.active$/.test(s))) {
                stateRules.push(`${path} ${selector}`)
                if (!selectors.includes(`${selector}:hover:not(:disabled)`)) missing.push(`${path} ${selector}`)
            }
        }
        expect(stateRules.length).toBeGreaterThanOrEqual(4)
        expect(missing).toEqual([])
    })

    // The UI is red for dark adaptation; a hue belongs in `:root` with a name. Shadows and
    // scrims stay neutral black or white and may be written in place.
    it.each(Object.keys(sources))('%s takes every colour from the theme', (path) => {
        const css = path.endsWith('.css')
            ? sources[path].replace(/:root\s*\{[^}]*\}/, '')
            : [...sources[path].matchAll(/<style[^>]*>([\s\S]*?)<\/style>/g)].map(([, body]) => body).join('\n')
        const literals = css.match(/#[0-9a-fA-F]{3,8}\b|rgba?\([^)]*\)/g) ?? []
        const coloured = literals.filter((value) => !/^rgba\((0, 0, 0|255, 255, 255), [0-9.]+\)$/.test(value))
        expect(coloured).toEqual([])
    })

    // The browser paints its own bar with it, over the header: it was blue on a red-only UI.
    it('gives the browser\'s bar the header\'s colour', () => {
        const [, bar] = readFileSync('index.html', 'utf8').match(/name="theme-color" content="([^"]+)"/)!
        expect(sources['./assets/main.css']).toContain(`--surface-elevated: ${bar};`)
    })

    // `100vh` is a phone's page without its address bar: `/guest`'s buttons sat under it.
    it.each(Object.keys(sources).filter((path) => path.endsWith('.vue')))('%s takes its heights from --viewport-height', (path) => {
        expect(sources[path].match(/\b\d+d?vh\b/g)).toBeNull()
    })
})
