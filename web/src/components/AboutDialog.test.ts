import {flushPromises, mount} from '@vue/test-utils'
import AboutDialog from './AboutDialog.vue'

vi.mock('../composables/api', async (importOriginal) =>
    (await import('../test/mockApi')).mockApi(await importOriginal(), {
            getLicenseStatus: vi.fn(async () => ({active: false, can_activate: true, details: null})),
            getCredits: vi.fn(async () => (await import('../test/fixtures')).creditsAnswer()),
    }))

import {getCredits, getLicenseStatus, getSoftwareLicenses, updateLicense} from '../composables/api'
import type {LicenseStatus} from '../composables/api.types'
import {DOWNLOAD_URL, PRO_UPGRADE_URL} from '../constants'
import {credit, creditsAnswer} from '../test/fixtures'

const ACTIVE: LicenseStatus = {
    active: true,
    can_activate: true,
    details: {
        name: 'Ada Observer',
        email: 'ada@example.org',
        issued_at: '2026-01-01T00:00:00Z',
        expires_at: '2099-01-01T00:00:00Z',
    },
}

const LICENSE_TAB = 0
const LEGAL_TAB = 1

async function mountDialog() {
    const wrapper = mount(AboutDialog)
    await flushPromises()
    return wrapper
}

type Wrapper = Awaited<ReturnType<typeof mountDialog>>

async function openTab(wrapper: Wrapper, tab: number) {
    await wrapper.findAll('.tabs .btn-option')[tab].trigger('click')
}

function coreFold(wrapper: Wrapper) {
    return wrapper.find<HTMLDetailsElement>('details.core-license')
}

/** A click on a fold's summary, as the browser handles it: `open` flips, then `toggle` fires. */
async function toggle(fold: ReturnType<typeof coreFold>) {
    fold.find<HTMLElement>('summary').element.click()
    await flushPromises()
}

describe('AboutDialog', () => {
    afterEach(() => {
        vi.restoreAllMocks()
    })

    it('names the version and the free edition without a licence, Push-To no reason to buy one', async () => {
        const wrapper = await mountDialog()

        expect(wrapper.find('.version-badge').text()).toBe('v1.2.3')
        expect(wrapper.find('.status-badge.tone-warning').text()).toContain('Pro License Not Active')
        expect(wrapper.find('.community-text').text()).toContain('GoTo')
        expect(wrapper.find('.community-text').text()).not.toContain('Push-To')
        expect(wrapper.find('.community-text a').attributes('href')).toBe(PRO_UPGRADE_URL)
    })

    // It asked for a licence and answered the paste with an error.
    it('sends a licence holder from a public-source build to the download', async () => {
        vi.mocked(getLicenseStatus).mockResolvedValueOnce({active: false, can_activate: false, details: null})
        const wrapper = await mountDialog()

        expect(wrapper.find('.community-text a').attributes('href')).toBe(DOWNLOAD_URL)
        expect(wrapper.find('.update-license-section').exists()).toBe(false)
    })

    it('shows who an active licence belongs to and how long it has left', async () => {
        vi.mocked(getLicenseStatus).mockResolvedValueOnce(ACTIVE)
        const wrapper = await mountDialog()

        const card = wrapper.find('.active-license-card')
        expect(card.text()).toContain('Ada Observer')
        expect(card.text()).toContain('ada@example.org')
        expect(card.find('.days-left').text()).toMatch(/\(\d+ days left\)/)
    })

    it('updates the licence from a pasted token and clears the field', async () => {
        vi.mocked(updateLicense).mockResolvedValueOnce(ACTIVE)
        const wrapper = await mountDialog()

        const button = wrapper.find<HTMLButtonElement>('.update-btn')
        expect(button.element.disabled).toBe(true)
        await wrapper.find('.license-input').setValue('  token-123  ')
        await button.trigger('click')
        await flushPromises()

        expect(updateLicense).toHaveBeenCalledWith('token-123')
        expect(wrapper.find('.alert-success').exists()).toBe(true)
        expect(wrapper.find<HTMLTextAreaElement>('.license-input').element.value).toBe('')
        expect(wrapper.find('.active-license-card').exists()).toBe(true)
        expect(wrapper.emitted('licensed')).toHaveLength(1)
    })

    it('says why a token was refused', async () => {
        vi.mocked(updateLicense).mockRejectedValueOnce(new Error('Invalid signature'))
        const wrapper = await mountDialog()

        await wrapper.find('.license-input').setValue('bad')
        await wrapper.find('.update-btn').trigger('click')
        await flushPromises()

        expect(wrapper.find('.alert-error').text()).toContain('Invalid signature')
        expect(wrapper.emitted('licensed')).toBeUndefined()
    })

    it('shows the licence status error when it cannot be read', async () => {
        vi.mocked(getLicenseStatus).mockRejectedValueOnce(new Error('Server unavailable'))
        const wrapper = await mountDialog()

        expect(wrapper.find('.alert-error').text()).toContain('Server unavailable')
    })

    it('names the tabs in order: licence, then credits and legal', async () => {
        const wrapper = await mountDialog()
        expect(wrapper.findAll('.tabs .btn-option').map((tab) => tab.text())).toEqual([
            'Pro License', 'Credits & Legal',
        ])
    })

    it('marks the active tab', async () => {
        const wrapper = await mountDialog()
        const tabs = () => wrapper.findAll('.tabs .btn-option').map((tab) => tab.classes().includes('active'))

        expect(tabs()).toEqual([true, false])
        await openTab(wrapper, LEGAL_TAB)
        expect(tabs()).toEqual([false, true])
        await openTab(wrapper, LICENSE_TAB)
        expect(tabs()).toEqual([true, false])
    })

    it("puts the edition's licence first, folded, under its own name", async () => {
        const wrapper = await mountDialog()
        await openTab(wrapper, LEGAL_TAB)

        const core = coreFold(wrapper)
        expect(core.find('summary').text()).toBe('CORE TITLE')
        expect(core.element.open).toBe(false)
        // In the page while folded, so the browser's find can open it.
        expect(core.find('#about-core-license').text()).toBe('CORE TEXT')
    })

    it('orders the licence, the cards with their licences, the other components, then the notes', async () => {
        const wrapper = await mountDialog()
        await openTab(wrapper, LEGAL_TAB)

        const order = [...wrapper.element.querySelectorAll(
            '.core-license > summary, .credit-group-title, .credit-name, .credit-licence-fold > summary, '
            + '.other-title, .other-components > details > summary',
        )].map((node) => node.textContent?.trim())
        expect(order).toEqual([
            'CORE TITLE', 'Image formats', 'CFITSIO', 'License',
            'Other open-source components (1)', 'Rust crates (1)', 'Disclaimer of liability',
        ])
    })

    // The whole notice in one box was a wall of text no observer read.
    it('shows no licence text but its own until a fold is opened', async () => {
        const wrapper = await mountDialog()
        await openTab(wrapper, LEGAL_TAB)

        expect(wrapper.findAll('.license-text').map((pre) => pre.text())).toEqual(['CORE TEXT'])
        expect(wrapper.text()).not.toContain('THIRD PARTY')
        expect(wrapper.findAll('details').every((fold) => !(fold.element as HTMLDetailsElement).open)).toBe(true)
    })

    it("opens a card's own licence under the card", async () => {
        const wrapper = await mountDialog()
        await openTab(wrapper, LEGAL_TAB)
        const fold = wrapper.find('.credit-card').find<HTMLDetailsElement>('.credit-licence-fold')

        await toggle(fold)

        expect(fold.find('.notice-text-heading').text()).toBe('CFITSIO License (CFITSIO)')
        expect(fold.find('.license-text').text()).toBe('CFITSIO TEXT')
    })

    it('opens another component onto its own licence, within its group', async () => {
        const wrapper = await mountDialog()
        await openTab(wrapper, LEGAL_TAB)
        await toggle(wrapper.find<HTMLDetailsElement>('.component-group'))
        const rayon = wrapper.find<HTMLDetailsElement>('details.component')
        expect(rayon.find('.disclosure-title').text()).toBe('rayon 1.12.0')

        await toggle(rayon)

        expect(rayon.find('.license-text').text()).toBe('MIT TEXT')
    })

    it('folds each note under its own name', async () => {
        const wrapper = await mountDialog()
        await openTab(wrapper, LEGAL_TAB)
        const note = wrapper.find<HTMLDetailsElement>('.notice-note')

        await toggle(note)

        expect(note.find('.license-text').text()).toBe('AS IS')
    })

    it('names the licence generically when the server does not', async () => {
        vi.mocked(getCredits).mockResolvedValueOnce(creditsAnswer({core_title: ''}))
        const wrapper = await mountDialog()
        await openTab(wrapper, LEGAL_TAB)

        expect(coreFold(wrapper).find('summary').text()).toBe('Night Amplifier License')
    })

    it('shows the credits the server sends, in its order, from the same answer as the texts', async () => {
        vi.mocked(getCredits).mockResolvedValueOnce(creditsAnswer({
            credits: [
                {title: 'Plate solving & star data', credits: [credit({name: 'ASTAP'}), credit({name: 'Gaia DR3'})]},
                {title: 'Image formats', credits: [credit()]},
            ],
        }))
        const wrapper = await mountDialog()
        await openTab(wrapper, LEGAL_TAB)

        expect(wrapper.findAll('.credit-group-title').map((h) => h.text())).toEqual([
            'Plate solving & star data', 'Image formats',
        ])
        expect(wrapper.findAll('.credit-name').map((a) => a.text())).toEqual(['ASTAP', 'Gaia DR3', 'CFITSIO'])
        expect(getCredits).toHaveBeenCalledTimes(1)
    })

    // Both forms of the notice in one answer doubled what About downloads (Pro's to ~660 KB).
    it('asks for the notice by component, never the whole notice the EULA gate shows', async () => {
        const wrapper = await mountDialog()
        await openTab(wrapper, LEGAL_TAB)

        expect(getCredits).toHaveBeenCalledTimes(1)
        expect(getSoftwareLicenses).not.toHaveBeenCalled()
    })

    it('refuses an answer without the core licence', async () => {
        vi.mocked(getCredits).mockResolvedValueOnce(creditsAnswer({core_license: ''}))
        const wrapper = await mountDialog()
        await openTab(wrapper, LEGAL_TAB)

        expect(wrapper.find('.alert-error').text()).toContain('The server sent no license text.')
        expect(wrapper.find('.retry-btn').exists()).toBe(true)
    })

    // The tab used to show two empty boxes and only log the failure.
    it('says why the credits and licences did not load, and retries', async () => {
        vi.mocked(getCredits).mockRejectedValueOnce(new Error('offline'))
        const wrapper = await mountDialog()
        await openTab(wrapper, LEGAL_TAB)

        expect(wrapper.find('.version-badge').exists()).toBe(false)
        expect(wrapper.find('.alert-error').text()).toContain('offline')
        expect(wrapper.find('.credit-card').exists()).toBe(false)
        expect(wrapper.find('details').exists()).toBe(false)

        await wrapper.find('.retry-btn').trigger('click')
        await flushPromises()

        expect(wrapper.find('.version-badge').text()).toBe('v1.2.3')
        expect(coreFold(wrapper).find('summary').text()).toBe('CORE TITLE')
        expect(wrapper.find('#about-core-license').text()).toBe('CORE TEXT')
        expect(wrapper.findAll('.credit-name').map((a) => a.text())).toEqual(['CFITSIO'])
        expect(wrapper.find('.component-group summary').text()).toBe('Rust crates (1)')
    })

    it('starts with everything folded every time it opens', async () => {
        const first = await mountDialog()
        await openTab(first, LEGAL_TAB)
        for (const selector of ['.core-license', '.credit-licence-fold', '.component-group', '.notice-note']) {
            await toggle(first.find<HTMLDetailsElement>(selector))
        }
        expect(first.findAll('details').some((fold) => (fold.element as HTMLDetailsElement).open)).toBe(true)
        first.unmount()

        const again = await mountDialog()
        await openTab(again, LEGAL_TAB)
        expect(again.findAll('details').every((fold) => !(fold.element as HTMLDetailsElement).open)).toBe(true)
    })

    it('closes from its own close button', async () => {
        const wrapper = await mountDialog()
        await wrapper.find('.btn-close').trigger('click')
        expect(wrapper.emitted('close')).toHaveLength(1)
    })
})
