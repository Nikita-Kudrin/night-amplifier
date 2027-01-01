/**
 * The free edition and the licence that unlocks it, through the real stores and panels: a
 * server whose Pro switches are saved on but locked, then a pasted licence.
 */
import {describe, it, expect, vi, beforeEach, afterEach} from 'vitest'
import {flushPromises, mount} from '@vue/test-utils'
import type {VueWrapper} from '@vue/test-utils'
import {capabilities, proCapabilities, settings} from './test/fixtures'
import {findToggleByLabel} from './test/settingsPanel'
import type * as Api from './composables/api'

vi.mock('./composables/api', async (importOriginal) =>
    (await import('./test/mockApi')).mockApi(await importOriginal<typeof Api>(), {
        getLicenseStatus: vi.fn(async () => ({active: false, can_activate: true, details: null})),
        updateLicense: vi.fn(async () => ({active: true, can_activate: true, details: null})),
    }))

vi.mock('./composables/useEventStream', async (importOriginal) => {
    const {createEventStreamStub} = await import('./test/eventStream')
    return {...await importOriginal(), useEventStream: vi.fn(() => createEventStreamStub())}
})

import App from './App.vue'
import {getCapabilities, getSettings, updateLicense, updateSettings} from './composables/api'

const FREE = capabilities({push_to: {astap_solver: true, goto: false}})

describe('The free edition and its licence', () => {
    let wrapper: VueWrapper

    beforeEach(async () => {
        vi.clearAllMocks()
        vi.mocked(getCapabilities).mockResolvedValue(FREE)
        vi.mocked(getSettings).mockResolvedValue(
            settings({eula_accepted: true, background_subtraction: true, background_neutralization: true}),
        )
        wrapper = mount(App, {
            global: {stubs: {LiveView: true, StatusBar: true, HardwareBenchmarkOverlay: true, CameraPanel: true, CaptureControls: true}},
        })
        await flushPromises()
        await wrapper.get('[data-test="tab-settings"]').trigger('click')
        await flushPromises()
    })

    afterEach(() => wrapper.unmount())

    const backgroundSubtraction = () => {
        const {checked, disabled} = findToggleByLabel(wrapper, 'Background Subtraction').element
        return {checked, disabled}
    }

    async function paste(token: string) {
        await wrapper.get('button[title="About"]').trigger('click')
        await flushPromises()
        await wrapper.get('.license-input').setValue(token)
        await wrapper.get('.update-btn').trigger('click')
        await flushPromises()
    }

    // The server unlocked at once; the page kept every control locked until a reload.
    it('unlocks the open page when a licence is pasted, and the saved choice comes on', async () => {
        expect(backgroundSubtraction()).toEqual({checked: false, disabled: true})
        vi.mocked(getCapabilities).mockResolvedValue(proCapabilities())

        await paste('NAPRO-token')

        expect(backgroundSubtraction()).toEqual({checked: true, disabled: false})
        expect(updateSettings).not.toHaveBeenCalled()
    })

    it('stays locked when the licence is refused', async () => {
        vi.mocked(updateLicense).mockRejectedValueOnce(new Error('License verification failed'))

        await paste('bad')

        expect(wrapper.text()).toContain('License verification failed')
        expect(getCapabilities).toHaveBeenCalledTimes(1)
        expect(backgroundSubtraction()).toEqual({checked: false, disabled: true})
    })

    // What a locked switch shows is not what is saved: sending it would lose the choice.
    it('sends nothing of a locked switch along with another setting', async () => {
        await findToggleByLabel(wrapper, 'Background Neutralisation').setValue(false)
        await flushPromises()

        expect(updateSettings).toHaveBeenCalledExactlyOnceWith({background_neutralization: false})
    })
})
