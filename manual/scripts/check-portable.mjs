// Fails the build on Markdown that only VitePress understands. skycontrast.com renders the same
// files with another parser, which would print `:::` as text and lose a root-absolute link.
import {readdirSync, readFileSync} from 'node:fs'

const MANUAL = new URL('../', import.meta.url)
/** VitePress' landing page; the website builds its own from `navigation.json`. */
const VITEPRESS_ONLY = 'index'

const RULES = [
    [/^\s*:::/m, 'a `:::` block: use <details> or a blockquote'],
    [/<!--\s*@include/, 'an @include: put the text in the page'],
    [/\{\{/, 'a `{{ }}` expression'],
    [/\]\(\//, 'a root-absolute link: use ./page.md'],
    [/\]\((?:\.\/)?[\w-]+\.html/, 'a link to .html: use ./page.md'],
    [/\s(?:href|src)="/, 'an HTML link or image: use Markdown'],
    [/!\[[^\]]*\]\(https?:/, 'a remote image: it is missing offline'],
]

function withoutCode(markdown) {
    return markdown.replace(/^```[\s\S]*?^```/gm, '').replace(/`[^`\n]*`/g, '')
}

function problemsIn(markdown) {
    const text = withoutCode(markdown)
    return RULES.filter(([pattern]) => pattern.test(text)).map(([, problem]) => problem)
}

function navigationProblems(pages, titles) {
    const listed = new Set(pages.map(({id}) => id))
    return [
        ...pages.filter(({id}) => !titles.has(id)).map(({id}) => `navigation.json lists ${id}, which has no page`),
        ...[...titles.keys()].filter((id) => !listed.has(id)).map((id) => `${id}.md is missing from navigation.json`),
        ...pages.filter(({id, title}) => titles.has(id) && titles.get(id) !== title)
            .map(({id, title}) => `${id}.md starts with "# ${titles.get(id)}", navigation.json calls it "${title}"`),
        ...pages.filter(({description}) => !description).map(({id}) => `navigation.json has no description for ${id}`),
    ]
}

const ids = readdirSync(MANUAL)
    .filter((file) => file.endsWith('.md'))
    .map((file) => file.slice(0, -'.md'.length))
    .filter((id) => id !== VITEPRESS_ONLY)
const sources = new Map(ids.map((id) => [id, readFileSync(new URL(`${id}.md`, MANUAL), 'utf8')]))
const titles = new Map([...sources].map(([id, text]) => [id, text.match(/^# (.+)/)?.[1]]))
const {sections} = JSON.parse(readFileSync(new URL('navigation.json', MANUAL), 'utf8'))

const problems = [
    ...[...sources].flatMap(([id, text]) => problemsIn(text).map((problem) => `${id}.md has ${problem}`)),
    ...navigationProblems(sections.flatMap(({pages}) => pages), titles),
]
if (problems.length > 0) {
    console.error(`The manual is not portable:\n${problems.map((problem) => `  ${problem}`).join('\n')}`)
    process.exit(1)
}
console.log(`Portable Markdown checked on ${ids.length} pages.`)
