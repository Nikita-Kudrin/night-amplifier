import {flushPromises, mount} from '@vue/test-utils'
import OtherComponents from './OtherComponents.vue'
import type {ComponentGroup, NoticeText} from '../composables/api.types'

const TEXTS: NoticeText[] = [
    {heading: 'MIT License (MIT)', body: 'MIT TEXT'},
    {heading: 'Apache License 2.0 (Apache-2.0)', body: 'APACHE TEXT'},
    {heading: 'Native libraries compiled into the application', body: '* AWS-LC (via aws-lc-sys 0.44.0)'},
    {heading: 'Disclaimer of liability for third-party components', body: 'AS IS'},
    {heading: 'Open source licenses and attributions', body: 'Listed below.'},
]

const GROUPS: ComponentGroup[] = [
    {
        title: 'Rust crates',
        intro: 'The crates below.',
        components: [
            {name: 'aws-lc-sys', version: '0.44.0', licences: ['Apache-2.0', 'MIT'], texts: [2, 1, 0]},
            {name: 'zeta', version: '0.1.0', licences: ['MIT'], texts: [0]},
        ],
    },
    {
        title: 'Native libraries compiled into the application',
        intro: '',
        components: [{name: 'Unlisted thing', version: null, licences: [], texts: [2]}],
    },
]

function mountList(groups = GROUPS, notes = [3, 4]) {
    return mount(OtherComponents, {props: {groups, notes, texts: TEXTS}})
}

type Wrapper = ReturnType<typeof mountList>

/** The top-level folds: each group, then each note. */
function folds(wrapper: Wrapper) {
    return wrapper.findAll<HTMLDetailsElement>('.other-components > details')
}

function rows(wrapper: Wrapper) {
    return wrapper.findAll<HTMLDetailsElement>('details.component')
}

/** A click on a fold's summary, as the browser handles it: `open` flips, then `toggle` fires. */
async function open(fold: ReturnType<typeof folds>[number]) {
    fold.find<HTMLElement>('summary').element.click()
    await flushPromises()
}

describe('OtherComponents', () => {
    it('counts what no card names and folds each of the notice\'s groups, with its own count', () => {
        const wrapper = mountList()

        expect(wrapper.find('.other-title').text()).toBe('Other open-source components (3)')
        expect(folds(wrapper).map((fold) => fold.find('summary').text())).toEqual([
            'Rust crates (2)',
            'Native libraries compiled into the application (1)',
            'Disclaimer of liability for third-party components',
            'Open source licenses and attributions',
        ])
        expect(folds(wrapper).every((fold) => !fold.element.open)).toBe(true)
        // Lazy: a folded group renders none of its hundreds of rows.
        expect(rows(wrapper)).toHaveLength(0)
    })

    it('lists a group\'s components, each its own fold named with its version and licences', async () => {
        const wrapper = mountList()
        await open(folds(wrapper)[0])

        expect(wrapper.find('.component-intro').text()).toBe('The crates below.')
        const summaries = rows(wrapper).map((row) => row.find('summary'))
        expect(summaries.map((summary) => summary.find('.disclosure-title').text())).toEqual(['aws-lc-sys 0.44.0', 'zeta 0.1.0'])
        expect(summaries[0].findAll('.component-licence').map((pill) => pill.text())).toEqual(['Apache-2.0', 'MIT'])
        expect(rows(wrapper).every((row) => !row.element.open)).toBe(true)
        expect(wrapper.find('.license-text').exists()).toBe(false)
    })

    it('opens one component onto its own texts, its note first', async () => {
        const wrapper = mountList()
        await open(folds(wrapper)[0])
        const aws = rows(wrapper)[0]
        await open(aws)

        expect(aws.findAll('.notice-text-heading').map((h) => h.text())).toEqual([
            'Native libraries compiled into the application', 'Apache License 2.0 (Apache-2.0)', 'MIT License (MIT)',
        ])
        expect(aws.findAll('.license-text').map((pre) => pre.text())).toEqual([
            '* AWS-LC (via aws-lc-sys 0.44.0)', 'APACHE TEXT', 'MIT TEXT',
        ])
        // Its neighbour stays folded.
        expect(rows(wrapper)[1].find('.license-text').exists()).toBe(false)
    })

    it('names a note-only component without a version, and its group without an intro', async () => {
        const wrapper = mountList()
        await open(folds(wrapper)[1])

        const row = rows(wrapper)[0]
        expect(row.find('summary').text()).toBe('Unlisted thing')
        expect(row.findAll('.component-licence')).toHaveLength(0)
        expect(wrapper.find('.component-intro').exists()).toBe(false)
    })

    it('folds each note under its section\'s name', async () => {
        const wrapper = mountList()
        const disclaimer = folds(wrapper)[2]
        await open(disclaimer)

        expect(disclaimer.find('.license-text').text()).toBe('AS IS')
    })

    it('keeps the notes without a count when every component is on a card', () => {
        const wrapper = mountList([])

        expect(wrapper.find('.other-title').exists()).toBe(false)
        expect(folds(wrapper)).toHaveLength(2)
    })

    it('renders nothing when the notice leaves nothing over', () => {
        expect(mountList([], []).find('.other-components').exists()).toBe(false)
    })
})
