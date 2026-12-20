import {flushPromises, mount} from '@vue/test-utils'
import CreditsList from './CreditsList.vue'
import {credit} from '../test/fixtures'
import type {CreditEntryGroup, NoticeText} from '../composables/api.types'

const GAIA_ACKNOWLEDGEMENT = 'This work has made use of data from the European Space Agency (ESA) mission Gaia.'

const GROUPS: CreditEntryGroup[] = [
    {
        title: 'Plate solving & star data',
        credits: [
            credit({name: 'ASTAP', by: 'Han Kleijn', url: 'https://www.hnsky.org/', licences: ['MPL-2.0'], texts: [2]}),
            credit({name: 'Gaia DR3', licences: ['CC-BY-NC-3.0-IGO'], acknowledgement: GAIA_ACKNOWLEDGEMENT, texts: [2]}),
            credit({name: 'Tycho-2', licences: [], texts: []}),
        ],
    },
    {title: 'Image formats', credits: [credit({texts: [0, 1]})]},
]

const TEXTS: NoticeText[] = [
    {heading: 'Native libraries compiled into the application', body: '* CFITSIO (via fitsio-sys 0.5.7)'},
    {heading: 'CFITSIO License (CFITSIO)', body: 'CFITSIO TEXT'},
    {heading: 'External plate solver', body: 'ASTAP, under the MPL-2.0'},
]

function mountList() {
    return mount(CreditsList, {props: {groups: GROUPS, texts: TEXTS}})
}

/** A click on a fold's summary, as the browser handles it: `open` flips, then `toggle` fires. */
async function open(fold: ReturnType<ReturnType<typeof mountList>['find']>) {
    fold.find<HTMLElement>('summary').element.click()
    await flushPromises()
}

describe('CreditsList', () => {
    it('shows each group under its title, entries in the order given', () => {
        const wrapper = mountList()
        const groups = wrapper.findAll('.credit-group')

        expect(groups.map((g) => g.find('.credit-group-title').text())).toEqual(['Plate solving & star data', 'Image formats'])
        expect(groups[0].findAll('.credit-name').map((a) => a.text())).toEqual(['ASTAP', 'Gaia DR3', 'Tycho-2'])
        expect(groups[1].findAll('.credit-name').map((a) => a.text())).toEqual(['CFITSIO'])
    })

    it('shows who made an entry, its licences and what it does for the app', () => {
        const card = mountList().findAll('.credit-card')[0]

        expect(card.find('.credit-by').text()).toBe('Han Kleijn')
        expect(card.findAll('.credit-licence').map((l) => l.text())).toEqual(['MPL-2.0'])
        expect(card.find('.credit-use').text()).toBe('Reads and writes FITS frames and stacks')
    })

    it('leaves the licence chips out when an entry has none', () => {
        const tycho = mountList().findAll('.credit-card')[2]
        expect(tycho.findAll('.credit-licence')).toHaveLength(0)
    })

    // The server's link exactly (ASTAP's author asked for his site, nothing else), opened apart.
    it('links each name to its own page in a new tab, without handing it the app as opener', () => {
        const link = mountList().find('.credit-name')

        expect(link.attributes('href')).toBe('https://www.hnsky.org/')
        expect(link.attributes('target')).toBe('_blank')
        expect(link.attributes('rel')).toBe('noopener noreferrer')
    })

    it('quotes an acknowledgement verbatim, and only where there is one', () => {
        const quotes = mountList().findAll('.credit-acknowledgement')

        expect(quotes.map((q) => q.text())).toEqual([GAIA_ACKNOWLEDGEMENT])
    })

    it('folds each card\'s own licence under it, rendered once opened', async () => {
        const cfitsio = mountList().findAll('.credit-card')[3]
        const fold = cfitsio.find<HTMLDetailsElement>('.credit-licence-fold')
        expect(fold.find('summary').text()).toBe('License')
        expect(fold.element.open).toBe(false)
        expect(fold.find('.license-text').exists()).toBe(false)

        await open(fold)

        expect(fold.findAll('.notice-text-heading').map((h) => h.text())).toEqual([
            'Native libraries compiled into the application', 'CFITSIO License (CFITSIO)',
        ])
        expect(fold.findAll('.license-text').map((pre) => pre.text())).toEqual([
            '* CFITSIO (via fitsio-sys 0.5.7)', 'CFITSIO TEXT',
        ])
    })

    it('gives cards sharing a text each their own fold', async () => {
        const cards = mountList().findAll('.credit-card')
        for (const card of cards.slice(0, 2)) await open(card.find('.credit-licence-fold'))

        expect(cards.slice(0, 2).map((card) => card.find('.license-text').text())).toEqual([
            'ASTAP, under the MPL-2.0', 'ASTAP, under the MPL-2.0',
        ])
    })

    it('offers no licence fold for a card the notice gives no text', () => {
        const tycho = mountList().findAll('.credit-card')[2]
        expect(tycho.find('.credit-licence-fold').exists()).toBe(false)
    })
})
