import {mount} from '@vue/test-utils'
import BaseDisclosure from './BaseDisclosure.vue'

function mountDisclosure(props: {lazy?: boolean, open?: boolean} = {}) {
    return mount(BaseDisclosure, {
        props: {title: 'The licence', ...props},
        slots: {default: '<pre class="body-text">TEXT</pre>'},
    })
}

/** A click on the summary, as the browser handles it: toggles `open`, then fires `toggle`. */
async function clickSummary(wrapper: ReturnType<typeof mountDisclosure>) {
    wrapper.find('summary').element.click()
    await new Promise((resolve) => setTimeout(resolve))
}

describe('BaseDisclosure', () => {
    it('starts folded, under its title', () => {
        const wrapper = mountDisclosure()

        expect(wrapper.find<HTMLDetailsElement>('details').element.open).toBe(false)
        expect(wrapper.find('summary').text()).toBe('The licence')
    })

    // Find-in-page opens a folded section only if its text is there to find.
    it('keeps an eager body in the page while folded', () => {
        expect(mountDisclosure().find('.body-text').text()).toBe('TEXT')
    })

    it('renders a lazy body on the first open and keeps it once folded again', async () => {
        const wrapper = mountDisclosure({lazy: true})
        expect(wrapper.find('.body-text').exists()).toBe(false)

        await clickSummary(wrapper)
        expect(wrapper.find('.body-text').text()).toBe('TEXT')

        await clickSummary(wrapper)
        expect(wrapper.find<HTMLDetailsElement>('details').element.open).toBe(false)
        expect(wrapper.find('.body-text').exists()).toBe(true)
    })

    it('reports each open and fold through v-model:open', async () => {
        const wrapper = mountDisclosure()

        await clickSummary(wrapper)
        await clickSummary(wrapper)

        expect(wrapper.emitted('update:open')).toEqual([[true], [false]])
    })

    it('opens when its parent says so, rendering a lazy body', async () => {
        const wrapper = mountDisclosure({lazy: true, open: false})

        await wrapper.setProps({open: true})

        expect(wrapper.find<HTMLDetailsElement>('details').element.open).toBe(true)
        expect(wrapper.find('.body-text').text()).toBe('TEXT')
    })

    it('puts the extra slot in the summary, after the title', () => {
        const wrapper = mount(BaseDisclosure, {
            props: {title: 'zeta 0.1.0'},
            slots: {extra: '<span class="pill">MIT</span>'},
        })

        expect(wrapper.find('summary').text()).toBe('zeta 0.1.0MIT')
        expect(wrapper.find('summary .pill').exists()).toBe(true)
    })

    it('marks a compact row, and only that', () => {
        expect(mountDisclosure().classes()).not.toContain('compact')
        expect(mount(BaseDisclosure, {props: {title: 'row', compact: true}}).classes()).toContain('compact')
    })

    it('hides the chevron from screen readers, which read the summary', () => {
        expect(mountDisclosure().find('svg').attributes('aria-hidden')).toBe('true')
    })
})
