import {beforeEach, describe, expect, it, vi} from 'vitest'
import {flushPromises} from '@vue/test-utils'
import {mountWithDefaults} from '../test/mount'
import {settings} from '../test/fixtures'
import type {SettingsOverrides} from '../test/fixtures'
import {NO_MOUNT} from '../composables/events/mountEvents'
import type {MountStatus} from '../composables/api.types'
import TelescopeSection from './TelescopeSection.vue'

vi.mock('../composables/api', async (importOriginal) =>
    (await import('../test/mockApi')).mockApi(await importOriginal(), {
        listTelescopes: vi.fn(),
        connectTelescope: vi.fn(),
        disconnectTelescope: vi.fn(),
        stopTelescope: vi.fn(),
        unparkTelescope: vi.fn(),
        setTelescopeSite: vi.fn(),
    }))

import {
    connectTelescope,
    disconnectTelescope,
    listTelescopes,
    setTelescopeSite,
    stopTelescope,
    unparkTelescope,
} from '../composables/api'

const CONNECTED: MountStatus = {...NO_MOUNT, link: 'connected', device: 'EQMod Mount', can_slew: true}

function section(
    mount: Partial<MountStatus> = {},
    applySettings = vi.fn(async () => settings()),
    overrides: SettingsOverrides = {},
) {
    return mountWithDefaults(TelescopeSection, {
        provide: {eventStream: {mount: {...NO_MOUNT, ...mount}}, settings: settings(overrides), applySettings},
    })
}

const press = async (wrapper: ReturnType<typeof section>, text: string) => {
    const button = wrapper.findAll('button').find((b) => b.text().includes(text))
    if (!button) throw new Error(`no "${text}" in: ${wrapper.text()}`)
    await button.trigger('click')
    await flushPromises()
}

describe('TelescopeSection', () => {
    beforeEach(() => {
        vi.mocked(listTelescopes).mockResolvedValue([{name: 'EQMod Mount', connected: false}])
        vi.mocked(connectTelescope).mockReset().mockResolvedValue(CONNECTED)
        vi.mocked(unparkTelescope).mockResolvedValue(CONNECTED)
        vi.mocked(disconnectTelescope).mockResolvedValue({...NO_MOUNT})
        vi.mocked(setTelescopeSite).mockReset().mockResolvedValue(CONNECTED)
    })

    it('connects the only telescope with one press', async () => {
        await press(section(), 'Connect telescope')
        expect(connectTelescope).toHaveBeenCalledWith('EQMod Mount', undefined)
    })

    it('asks which, when there are several', async () => {
        vi.mocked(listTelescopes).mockResolvedValue([{name: 'EQMod Mount', connected: false}, {name: 'LX200 Basic', connected: false}])
        const wrapper = section()
        await press(wrapper, 'Connect telescope')
        expect(connectTelescope).not.toHaveBeenCalled()
        await wrapper.findAll('.telescope-list button')[1]!.trigger('click')
        expect(connectTelescope).toHaveBeenCalledWith('LX200 Basic', undefined)
    })

    it('says when no telescope driver runs', async () => {
        vi.mocked(listTelescopes).mockResolvedValue([])
        const wrapper = section()
        await press(wrapper, 'Connect telescope')
        expect(wrapper.text()).toContain('no telescope driver')
    })

    it('asks for the port only once a connect failed, and shows the driver\'s reason', async () => {
        vi.mocked(connectTelescope).mockRejectedValueOnce(new Error('The telescope refused: Port failure'))
        const wrapper = section()
        expect(wrapper.find('.telescope-port').exists()).toBe(false)
        await press(wrapper, 'Connect telescope')
        expect(wrapper.text()).toContain('Port failure')

        await wrapper.get('.port-kind').setValue('network')
        await wrapper.get('.telescope-port input').setValue('192.168.4.1:4030')
        await wrapper.get('.telescope-port').trigger('submit')
        await flushPromises()
        expect(connectTelescope).toHaveBeenLastCalledWith('EQMod Mount', {kind: 'network', host: '192.168.4.1', port: 4030})
        expect(wrapper.find('.telescope-port').exists()).toBe(false)
    })

    it('takes a USB port as typed', async () => {
        vi.mocked(connectTelescope).mockRejectedValueOnce(new Error('refused'))
        const wrapper = section()
        await press(wrapper, 'Connect telescope')
        await wrapper.get('.telescope-port input').setValue(' /dev/ttyACM0 ')
        await wrapper.get('.telescope-port').trigger('submit')
        expect(connectTelescope).toHaveBeenLastCalledWith('EQMod Mount', {kind: 'serial', path: '/dev/ttyACM0'})
    })

    it('unparks a parked mount and disconnects', async () => {
        const wrapper = section({...CONNECTED, parked: true})
        expect(wrapper.text()).toContain('Parked')
        await press(wrapper, 'Unpark')
        expect(unparkTelescope).toHaveBeenCalled()
        await press(wrapper, 'Disconnect')
        expect(disconnectTelescope).toHaveBeenCalled()
        expect(section(CONNECTED).find('.unpark').exists()).toBe(false)
    })

    it('offers Stop while the link is down, when the slew chip has gone', async () => {
        expect(section(CONNECTED).find('.stop').exists()).toBe(false)
        await press(section({...CONNECTED, link: 'reconnecting'}), 'Stop')
        expect(stopTelescope).toHaveBeenCalledOnce()
    })

    it('asks a mount without a location for it, and accepts 0 for one of the two', async () => {
        expect(section(CONNECTED).find('.telescope-site').exists()).toBe(false)
        const wrapper = section({...CONNECTED, needs_site: true, notice: 'The telescope has no location'})
        expect(wrapper.get('.telescope-notice').text()).toContain('no location')
        const [latitude, longitude] = wrapper.findAll('.telescope-site input')
        await latitude!.setValue('51.5')
        expect(wrapper.get('.telescope-site button').attributes('disabled')).toBeDefined()
        await longitude!.setValue('0')
        await wrapper.get('.telescope-site').trigger('submit')
        expect(setTelescopeSite).toHaveBeenCalledWith(51.5, 0)
    })

    it('tells a telescope without motors from one that goes', () => {
        const wrapper = section({...CONNECTED, can_slew: false})
        expect(wrapper.text()).toContain('follow the arrow')
        expect(wrapper.text()).not.toContain('Lowest target')
    })

    it('saves its two settings, and puts an emptied limit back', async () => {
        const applySettings = vi.fn(async () => settings())
        const wrapper = section(CONNECTED, applySettings)
        await wrapper.get('input[type="checkbox"]').setValue(false)
        expect(applySettings).toHaveBeenCalledWith({mount_sync: false})
        const limit = wrapper.get<HTMLInputElement>('.min-altitude input')
        await limit.setValue('20')
        expect(applySettings).toHaveBeenLastCalledWith({mount_min_altitude_deg: 20})
        await limit.setValue('')
        expect(applySettings).toHaveBeenCalledTimes(2)
        expect(limit.element.value).toBe('10')
    })

    // Nothing here changed when the server clamped 70 to the 60 already in force, so nothing
    // redrew the field, and it went on showing a limit the telescope does not use.
    it('shows the limit in force again when the server takes less than was typed', async () => {
        const wrapper = section(CONNECTED, vi.fn(async () => settings()), {mount: {min_altitude_deg: 60}})
        const limit = wrapper.get<HTMLInputElement>('.min-altitude input')

        await limit.setValue('70')
        await flushPromises()

        expect(limit.element.value).toBe('60')
    })
})
