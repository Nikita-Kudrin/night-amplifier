// Fails the build on a link to a heading that does not exist. VitePress checks the page
// only: a renamed heading left its links landing on the top of the page, silently.
import {readdirSync, readFileSync} from 'node:fs'

const DIST = new URL('../.vitepress/dist/', import.meta.url)
const BASE = '/night-amplifier/'

const pages = new Map(
    readdirSync(DIST)
        .filter((file) => file.endsWith('.html'))
        .map((file) => {
            const html = readFileSync(new URL(file, DIST), 'utf8')
            const ids = new Set([...html.matchAll(/\sid="([^"]+)"/g)].map(([, id]) => id))
            const links = [...html.matchAll(/\shref="([^"#]*)#([^"]+)"/g)]
            return [file.replace(/\.html$/, ''), {ids, links}]
        }),
)

const broken = []
for (const [page, {links}] of pages) {
    for (const [, path, anchor] of links) {
        if (path && !path.startsWith(BASE)) continue
        const target = path ? path.slice(BASE.length).replace(/\.html$/, '') || 'index' : page
        if (!pages.get(target)?.ids.has(decodeURIComponent(anchor))) {
            broken.push(`  ${page}.md links to /${target}#${anchor}`)
        }
    }
}

if (broken.length > 0) {
    console.error(`${broken.length} link(s) to a missing heading:\n${broken.join('\n')}`)
    process.exit(1)
}
console.log(`Anchors checked on ${pages.size} pages.`)
