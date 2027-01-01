/** Quick edits of a group the server replaces whole, through the panel's save path (`useGroupWrites`). */
import {describe, it, expect, vi} from 'vitest'
import {flushPromises} from '@vue/test-utils'
import type {VueWrapper} from '@vue/test-utils'
import {ref} from 'vue'
import SettingsPanel from './SettingsPanel.vue'
import {capabilities, settings} from '../test/fixtures'
import {mountWithDefaults} from '../test/mount'
import {findSliderByLabel, findToggleByLabel} from '../test/settingsPanel'
import type * as Api from '../composables/api'
import type {Settings, UpdateSettingsRequest} from '../composables/api.types'

vi.mock('../composables/api', async (importOriginal) =>
    (await import('../test/mockApi')).mockApi(await importOriginal<typeof Api>()))

/** The panel over a stand-in for the settings store whose answers the test gives, in its own time. */
function mountPanel() {
    const server = ref(settings())
    const writes: {patch: UpdateSettingsRequest; answer: () => Promise<unknown>; refuse: () => Promise<unknown>}[] = []
    const applySettings = vi.fn((patch: UpdateSettingsRequest) => new Promise<Settings>((resolve, reject) => {
        // As sent: a later edit must not reach into it.
        const sent = JSON.parse(JSON.stringify(patch))
        writes.push({
            patch: sent,
            answer: () => {
                server.value = {...server.value, ...sent}
                resolve(server.value)
                return flushPromises()
            },
            refuse: () => {
                reject(new Error('refused'))
                return flushPromises()
            },
        })
    }))
    const base = capabilities()
    const wrapper = mountWithDefaults(SettingsPanel, {
        provide: {
            settings: server,
            applySettings,
            capabilities: capabilities({deep_sky: {...base.deep_sky, denoise: true, ai_denoise: true}}),
        },
    })
    return {wrapper, server, writes}
}

async function release(wrapper: VueWrapper, label: string, value: number) {
    const range = findSliderByLabel(wrapper, label).find<HTMLInputElement>('input[type="range"]')
    range.element.value = String(value)
    await range.trigger('input')
    await range.trigger('change')
}

const toggle = (wrapper: VueWrapper, label: string, on: boolean) => findToggleByLabel(wrapper, label).setValue(on)

describe('SettingsPanel, quick edits of one group', () => {
    // The first write's answer predates the second, and used to take its edit back out of
    // the panel: the third write then sent the group with the old value.
    it.each([
        {
            group: 'denoise' as const,
            edits: [
                (w: VueWrapper) => release(w, 'Background Grain', 0.8),
                (w: VueWrapper) => release(w, 'Structure strength', 0.3),
                (w: VueWrapper) => release(w, 'Detail', 0.6),
            ],
            wanted: {background_grain: 0.8, luma_strength: 0.3, detail: 0.6},
        },
        {
            group: 'denoise' as const,
            edits: [
                (w: VueWrapper) => release(w, 'Background Grain', 0.8),
                (w: VueWrapper) => toggle(w, 'AI denoising', true),
                (w: VueWrapper) => release(w, 'Background Grain', 0.7),
            ],
            wanted: {background_grain: 0.7, ai: true},
        },
        {
            group: 'sensor_correction' as const,
            edits: [
                (w: VueWrapper) => toggle(w, 'Row/Column Pattern Removal', false),
                (w: VueWrapper) => toggle(w, 'Superpixel Debayer', true),
                (w: VueWrapper) => release(w, 'Hot Pixel Threshold', 7),
            ],
            wanted: {fpn_removal: false, superpixel_debayer: true, hot_pixel_sigma: 7},
        },
        {
            group: 'raw_frame_saving' as const,
            edits: [
                (w: VueWrapper) => toggle(w, 'Live view', true),
                (w: VueWrapper) => toggle(w, 'Wanderer', true),
                (w: VueWrapper) => toggle(w, 'Stacking', true),
            ],
            wanted: {live_view: true, wanderer: true, stacking: true},
        },
    ])('$group keeps each edit over an earlier answer: $wanted', async ({group, edits, wanted}) => {
        const {wrapper, server, writes} = mountPanel()

        await edits[0](wrapper)
        await edits[1](wrapper)
        await writes[0].answer()
        await edits[2](wrapper)

        expect(writes).toHaveLength(3)
        expect(writes[2].patch[group]).toMatchObject(wanted)
        await writes[1].answer()
        await writes[2].answer()
        expect(server.value[group]).toMatchObject(wanted)
    })

    // Only while in flight: laid over every later answer, it would hide another client's edit.
    it('follows the server again once its writes are answered', async () => {
        const {wrapper, server, writes} = mountPanel()
        await release(wrapper, 'Background Grain', 0.8)
        await writes[0].answer()

        server.value = {...server.value, denoise: {...server.value.denoise, background_grain: 0.2}}
        await flushPromises()

        expect(findSliderByLabel(wrapper, 'Background Grain').props('modelValue')).toBe(0.2)
    })

    // The answer landed while the edit was laid over it, so the panel once kept showing
    // what it sent: a value the server clamps, or another client's, never appeared.
    it('shows the value the server took once the write settles', async () => {
        const {wrapper, server, writes} = mountPanel()
        await release(wrapper, 'Background Grain', 0.8)
        Object.assign(writes[0].patch.denoise ?? {}, {background_grain: 0.6})
        await writes[0].answer()

        expect(server.value.denoise.background_grain).toBe(0.6)
        expect(findSliderByLabel(wrapper, 'Background Grain').props('modelValue')).toBe(0.6)
    })

    it('shows the value in force once its write was refused', async () => {
        const {wrapper, writes} = mountPanel()
        await release(wrapper, 'Background Grain', 0.8)
        await writes[0].refuse()
        expect(wrapper.find('.alert-error').text()).toContain('refused')

        expect(findSliderByLabel(wrapper, 'Background Grain').props('modelValue')).toBe(0.5)
    })

    // A group's second write settles while another is still in flight: that one stays laid over.
    it('keeps a later edit laid over the answer an earlier write settles on', async () => {
        const {wrapper, writes} = mountPanel()
        await release(wrapper, 'Background Grain', 0.8)
        await release(wrapper, 'Structure strength', 0.3)
        await writes[0].answer()

        expect(findSliderByLabel(wrapper, 'Structure strength').props('modelValue')).toBe(0.3)
        await writes[1].answer()
        expect(findSliderByLabel(wrapper, 'Structure strength').props('modelValue')).toBe(0.3)
    })
})
