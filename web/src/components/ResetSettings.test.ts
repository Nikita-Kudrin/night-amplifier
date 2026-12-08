import {describe, it, expect, vi, beforeEach} from 'vitest'
import {flushPromises} from '@vue/test-utils'
import ResetSettings from './ResetSettings.vue'
import {mountWithDefaults} from '../test/mount'
import {settings} from '../test/fixtures'
import type {Settings} from '../composables/api.types'

/** The dialog teleports to <body>. */
function inBody(selector: string): HTMLElement | null {
    return document.querySelector<HTMLElement>(selector)
}

function mountReset(resetSettings = vi.fn(async () => settings())) {
    const wrapper = mountWithDefaults(ResetSettings, {provide: {resetSettings}})
    return {wrapper, resetSettings}
}

describe('ResetSettings', () => {
    beforeEach(() => {
        document.body.innerHTML = ''
    })

    it('asks before resetting anything', async () => {
        const {wrapper, resetSettings} = mountReset()

        await wrapper.find('[data-test="reset-settings"]').trigger('click')

        expect(inBody('[data-test="reset-confirm"]')).not.toBeNull()
        expect(resetSettings).not.toHaveBeenCalled()
    })

    it('resets once on confirm and closes the dialog', async () => {
        const {wrapper, resetSettings} = mountReset()

        await wrapper.find('[data-test="reset-settings"]').trigger('click')
        inBody('[data-test="reset-confirm"]')?.click()
        await flushPromises()

        expect(resetSettings).toHaveBeenCalledTimes(1)
        expect(inBody('[data-test="reset-confirm"]')).toBeNull()
    })

    it('resets nothing on cancel', async () => {
        const {wrapper, resetSettings} = mountReset()

        await wrapper.find('[data-test="reset-settings"]').trigger('click')
        inBody('[data-test="reset-cancel"]')?.click()
        await flushPromises()

        expect(resetSettings).not.toHaveBeenCalled()
        expect(inBody('[data-test="reset-confirm"]')).toBeNull()
    })

    it('holds the button off while the reset is in flight', async () => {
        let answer: (value: Settings) => void = () => {}
        const {wrapper} = mountReset(vi.fn(() => new Promise<Settings>((resolve) => (answer = resolve))))
        const button = wrapper.find<HTMLButtonElement>('[data-test="reset-settings"]')

        await button.trigger('click')
        inBody('[data-test="reset-confirm"]')?.click()
        await flushPromises()
        expect(button.element.disabled).toBe(true)

        answer(settings())
        await flushPromises()
        expect(button.element.disabled).toBe(false)
    })

    it('hands a failure to the guard and frees the button', async () => {
        const failure = new Error('Refused')
        const guard = vi.fn(async <T>(operation: () => Promise<T>) => {
            await operation().catch(() => {})
            return undefined
        })
        const wrapper = mountWithDefaults(ResetSettings, {
            props: {guard},
            provide: {resetSettings: vi.fn(async () => Promise.reject(failure))},
        })
        const button = wrapper.find<HTMLButtonElement>('[data-test="reset-settings"]')

        await button.trigger('click')
        inBody('[data-test="reset-confirm"]')?.click()
        await flushPromises()

        expect(guard).toHaveBeenCalledTimes(1)
        expect(button.element.disabled).toBe(false)
    })
})
