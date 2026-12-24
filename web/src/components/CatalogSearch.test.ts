/** The catalog search's list from the keyboard; what it searches for is `useCatalogSearch.test.ts`'s. */
import {afterEach, beforeEach, describe, expect, it, vi} from 'vitest'
import {flushPromises, mount} from '@vue/test-utils'
import CatalogSearch from './CatalogSearch.vue'
import {catalogEntry} from '../test/fixtures'

vi.mock('../composables/api', async (importOriginal) =>
    (await import('../test/mockApi')).mockApi(await importOriginal(), {
        searchCatalog: vi.fn(async () => [
            catalogEntry({designation: 'NGC 1976', name: 'Orion Nebula'}),
            catalogEntry({designation: 'NGC 1982', name: 'De Mairan', messier: 'M43'}),
        ]),
    }))

async function searched() {
    const wrapper = mount(CatalogSearch)
    const field = wrapper.get('input')
    await field.setValue('orion')
    await vi.advanceTimersByTimeAsync(300)
    await flushPromises()
    return {wrapper, field}
}

describe('CatalogSearch', () => {
    beforeEach(() => {
        vi.useFakeTimers()
    })
    afterEach(() => {
        vi.useRealTimers()
    })

    it('picks a result with the arrow keys and Enter', async () => {
        const {wrapper, field} = await searched()
        expect(field.attributes('aria-expanded')).toBe('true')

        await field.trigger('keydown', {key: 'ArrowDown'})
        await field.trigger('keydown', {key: 'ArrowDown'})
        const second = wrapper.findAll('[role=option]')[1]
        expect(second.classes()).toContain('active')
        expect(field.attributes('aria-activedescendant')).toBe(second.attributes('id'))
        await field.trigger('keydown', {key: 'Enter'})

        expect(wrapper.emitted('select')).toEqual([['NGC 1982']])
        expect(wrapper.find('[role=listbox]').exists()).toBe(false)
    })

    it('closes the results on Escape, and picks nothing with Enter after it', async () => {
        const {wrapper, field} = await searched()
        await field.trigger('keydown', {key: 'ArrowDown'})

        await field.trigger('keydown', {key: 'Escape'})
        await field.trigger('keydown', {key: 'Enter'})

        expect(wrapper.find('[role=listbox]').exists()).toBe(false)
        expect(wrapper.emitted('select')).toBeUndefined()
    })
})
