import {describe, expect, it} from 'vitest'
import {licenseNotice, MISSING_LICENSE_TEXTS} from './licenseNotice'

const notice = licenseNotice('TITLE', 'Intro.')

type Package = Parameters<typeof notice>[0][number]

/** A bundled package with no notice file unless one is given. */
function pkg(name: string, license: string, licenseText: string | null, noticeText: string | null = null): Package {
    return {name, version: '1.0.0', license, licenseText, noticeText}
}

describe('licenseNotice', () => {
    it('prints each licence text once, after the packages that share it, sorted by name', () => {
        const text = notice([pkg('zeta', 'MIT', 'MIT TEXT'), pkg('alpha', 'MIT', 'MIT TEXT\n')])

        expect(text).toContain('MIT, used by:\n    * alpha 1.0.0\n    * zeta 1.0.0\n\nMIT TEXT\n')
        expect(text.match(/MIT TEXT/g)).toHaveLength(1)
    })

    it('appends a NOTICE file to its licence text', () => {
        const text = notice([pkg('a', 'Apache-2.0', 'APACHE', 'NOTICE')])

        expect(text).toContain('APACHE\n\nNOTICE')
    })

    // The bare identifier was once printed as the "text" (lz4js read just "ISC").
    it('fails a package that ships no licence text', () => {
        expect(() => notice([pkg('bare', 'ISC', null)])).toThrow(/bare 1\.0\.0 ships no licence text/)
        expect(() => notice([pkg('blank', 'MIT', '  \n')])).toThrow()
    })

    it('takes a missing text from MISSING_LICENSE_TEXTS, with its copyright', () => {
        const text = notice([pkg('lz4js', 'ISC', null)])

        expect(text).toContain(MISSING_LICENSE_TEXTS['lz4js'])
        expect(text).toContain('Copyright (c) 2016 John Chadwick')
        expect(text).toContain('copyright notice and this permission notice appear in all copies')
    })
})
