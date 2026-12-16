import type {Dependency} from 'rollup-plugin-license'

/**
 * What an npm package bundled into a shipped build may be licensed under: deny.toml's
 * allow-list (plus 0BSD, which npm has and crates do not). A package outside it fails the build.
 */
export const ALLOWED_LICENSES =
    '(MIT OR Apache-2.0 OR BSD-2-Clause OR BSD-3-Clause OR ISC OR Zlib OR CC0-1.0 OR MIT-0 OR 0BSD)'

const RULE = '-'.repeat(72)

const ISC_PERMISSION = `Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.`

/**
 * Texts for bundled packages that ship no licence file, keyed by package name. Without one the
 * notice printed the bare identifier ("ISC" for lz4js), which reproduces no notice at all.
 * lz4js: package.json says ISC, neither npm nor github.com/Benzinga/lz4js has a licence file;
 * author and year from its package.json and first commit (2016-07-01).
 */
export const MISSING_LICENSE_TEXTS: Readonly<Record<string, string>> = {
    lz4js: `ISC License\n\nCopyright (c) 2016 John Chadwick\n\n${ISC_PERMISSION}`,
}

type Bundled = Pick<Dependency, 'name' | 'version' | 'license' | 'licenseText' | 'noticeText'>

/** The package's own licence and notice files, else its `MISSING_LICENSE_TEXTS` entry. */
function licenseTextOf(dep: Bundled): string {
    const own = [dep.licenseText, dep.noticeText]
        .filter((part): part is string => !!part?.trim())
        .map((part) => part.trim())
        .join('\n\n')
    const text = own || MISSING_LICENSE_TEXTS[dep.name ?? '']
    if (!text) {
        throw new Error(
            `${dep.name ?? '(unnamed)'} ${dep.version ?? ''} ships no licence text: read its licence ` +
                'and add the text to MISSING_LICENSE_TEXTS (web/build/licenseNotice.ts).',
        )
    }
    return text
}

/**
 * A `licenses.txt` section for one bundle: packages grouped under each distinct licence text,
 * printed once, as the Rust section does. Sorted, so an unchanged bundle writes the same file
 * (`scripts/licenses.sh --check` compares it). A package with no text fails the build.
 */
export function licenseNotice(title: string, intro: string): (dependencies: Bundled[]) => string {
    return (dependencies) => {
        const groups = new Map<string, {license: string; packages: string[]}>()
        const sorted = [...dependencies].sort((a, b) => (a.name ?? '').localeCompare(b.name ?? ''))
        for (const dep of sorted) {
            const license = dep.license ?? 'UNKNOWN'
            const text = licenseTextOf(dep)
            const group = groups.get(text) ?? {license, packages: []}
            group.packages.push(`${dep.name ?? '(unnamed)'} ${dep.version ?? ''}`.trim())
            groups.set(text, group)
        }

        const blocks = [...groups].map(([text, {license, packages}]) =>
            [RULE, `${license}, used by:`, ...packages.map((p) => `    * ${p}`), '', text, ''].join('\n'))
        const heading = ['='.repeat(72), title, '='.repeat(72), intro, ''].join('\n')
        return [heading, ...blocks].join('\n')
    }
}
