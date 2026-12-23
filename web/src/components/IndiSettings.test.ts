import {flushPromises, mount} from '@vue/test-utils'
import {ref} from 'vue'
import type {VueWrapper} from '@vue/test-utils'
import IndiSettings from './IndiSettings.vue'
import SettingsPanel from './SettingsPanel.vue'
import {proCapabilities, settings} from '../test/fixtures'
import {DEFAULT_CAPABILITIES} from '../constants'
import type {Capabilities} from '../composables/api.types'
import type {SettingsOverrides} from '../test/fixtures'
import {createEventStreamStub, emitEvent} from '../test/eventStream'
import {mountWithDefaults} from '../test/mount'
import type {EventStream} from '../composables/useEventStream'
import type {IndiDetectionResult, IndiProbeOutcome, IndiServerProbe} from '../composables/api.types'

vi.mock('../composables/api', async (importOriginal) =>
    (await import('../test/mockApi')).mockApi(await importOriginal<typeof Api>()))

import {detectIndiServers, testIndiServer} from '../composables/api'
import type * as Api from '../composables/api'
import {contextProvides} from '../composables/appContext'
import {createIndiEvents} from '../composables/events/indiEvents'

function mountSection(server: SettingsOverrides = {}, stream: EventStream = createEventStreamStub(), capabilities: Capabilities = DEFAULT_CAPABILITIES) {
    const save = vi.fn(async () => {})
    const wrapper = mount(IndiSettings, {
        props: {settings: settings(server), save},
        global: {provide: contextProvides({eventStream: stream, capabilities: ref(capabilities)})},
        attachTo: document.body,
    })
    return {wrapper, save, stream}
}

const box = (wrapper: VueWrapper) => wrapper.get<HTMLInputElement>('input[role=combobox]')
const button = (wrapper: VueWrapper, text: string) => {
    const found = wrapper.findAll('button').find((b) => b.text().startsWith(text))
    if (!found) throw new Error(`no ${text} button`)
    return found
}

async function pick(wrapper: VueWrapper, label: string) {
    await box(wrapper).trigger('focus')
    const option = wrapper.findAll('[role=option]').find((o) => o.text().startsWith(label))
    if (!option) throw new Error(`no ${label} option`)
    await option.trigger('mousedown')
}

async function type(wrapper: VueWrapper, text: string, key: 'Enter' | 'blur' = 'Enter') {
    await box(wrapper).trigger('focus')
    await box(wrapper).setValue(text)
    await (key === 'Enter' ? box(wrapper).trigger('keydown', {key: 'Enter'}) : box(wrapper).trigger('blur'))
}

const DETECTED: IndiDetectionResult = {
    servers: [
        {host: 'stellarmate.local', port: 7624, source: 'well_known_host',
         outcome: {kind: 'verified', devices: ['CCD Simulator'], cameras: 1, telescopes: 0}},
        {host: '10.0.0.12', port: 7624, source: 'network', outcome: {kind: 'unverified'}},
    ],
    timed_out: false,
}

describe('IndiSettings', () => {
    beforeEach(() => vi.clearAllMocks())
    afterEach(() => document.body.replaceChildren())

    it.each([
        [{state: 'idle'}, 'Automatic'],
        [{state: 'running'}, 'Automatic — searching…'],
        [{state: 'found', host: 'stellarmate.local', port: 7624, cameras: 1}, 'Automatic — stellarmate.local:7624'],
        [{state: 'not_found'}, 'Automatic — none found'],
    ] as const)('shows automatic detection %j as %j', (status, shown) => {
        const {wrapper} = mountSection({indi_server_mode: 'auto'}, createEventStreamStub({indiDetection: status}))
        expect(box(wrapper).element.value).toBe(shown)
    })

    it('follows the detection status as the server announces it', async () => {
        const stream = createEventStreamStub()
        const indi = createIndiEvents()
        stream.on('indi_detection', indi.handlers.indi_detection)
        const {wrapper} = mountSection({indi_server_mode: 'auto'}, {...stream, indiDetection: indi.state.indiDetection})

        emitEvent(stream, {type: 'indi_detection', status: {state: 'running'}})
        await flushPromises()

        expect(box(wrapper).element.value).toBe('Automatic — searching…')
    })

    it('shows Off, and a manual server as host:port', () => {
        expect(box(mountSection({indi_server_mode: 'off'}).wrapper).element.value).toBe('Off')
        const manual = mountSection({indi_server_mode: 'manual', indi_server_host: 'pi.lan', indi_server_port: 7625})
        expect(box(manual.wrapper).element.value).toBe('pi.lan:7625')
    })

    it('saves Off and Automatic as modes alone', async () => {
        const {wrapper, save} = mountSection({indi_server_mode: 'manual', indi_server_host: 'pi.lan'})

        await pick(wrapper, 'Off')
        await pick(wrapper, 'Automatic')

        expect(save.mock.calls).toEqual([[{indi_server_mode: 'off'}], [{indi_server_mode: 'auto'}]])
    })

    it('saves a typed server as manual, host and port in one save', async () => {
        const {wrapper, save} = mountSection()

        await type(wrapper, 'pi.lan:7625')

        expect(save).toHaveBeenCalledExactlyOnceWith({
            indi_server_mode: 'manual', indi_server_host: 'pi.lan', indi_server_port: 7625,
        })
    })

    it('saves a typed server on leaving the field, and nothing while typing', async () => {
        const {wrapper, save} = mountSection()
        await box(wrapper).trigger('focus')
        await box(wrapper).setValue('stellarmate.local')
        expect(save).not.toHaveBeenCalled()

        await box(wrapper).trigger('blur')

        expect(save).toHaveBeenCalledExactlyOnceWith({
            indi_server_mode: 'manual', indi_server_host: 'stellarmate.local', indi_server_port: 7624,
        })
    })

    it('says what is wrong with a typed server and saves nothing', async () => {
        const {wrapper, save} = mountSection()

        await type(wrapper, 'pi.lan:99999')

        expect(save).not.toHaveBeenCalled()
        expect(wrapper.get('[role=alert]').text()).toContain('1 to 65535')
    })

    it('lists what Detect found, scanning the network only when ticked', async () => {
        vi.mocked(detectIndiServers).mockResolvedValue(DETECTED)
        const {wrapper} = mountSection()

        await button(wrapper, 'Detect').trigger('click')
        await flushPromises()
        expect(detectIndiServers).toHaveBeenLastCalledWith({scanNetwork: false})
        expect(wrapper.text()).toContain('Found 1 server')

        await wrapper.get('input[type=checkbox]').setValue(true)
        await button(wrapper, 'Detect').trigger('click')
        await flushPromises()
        expect(detectIndiServers).toHaveBeenLastCalledWith({scanNetwork: true})

        await box(wrapper).trigger('focus')
        const rows = wrapper.findAll('[role=option]').map((o) => [o.text(), o.attributes('aria-disabled') ?? null])
        expect(rows).toEqual([
            ['Automatic (detect at startup)', null],
            ['Off', null],
            ['stellarmate.local:76241 camera', null],
            ['10.0.0.12:7624no driver running', 'true'],
        ])
    })

    it('saves a verified server picked from the list, and never an unverified one', async () => {
        vi.mocked(detectIndiServers).mockResolvedValue(DETECTED)
        const {wrapper, save} = mountSection()
        await button(wrapper, 'Detect').trigger('click')
        await flushPromises()

        await pick(wrapper, '10.0.0.12')
        expect(save).not.toHaveBeenCalled()

        await pick(wrapper, 'stellarmate.local')
        expect(save).toHaveBeenCalledExactlyOnceWith({
            indi_server_mode: 'manual', indi_server_host: 'stellarmate.local', indi_server_port: 7624,
        })
    })

    it('says so when Detect finds nothing, or stopped at its limit', async () => {
        vi.mocked(detectIndiServers).mockResolvedValue({servers: [], timed_out: true})
        const {wrapper} = mountSection()

        await button(wrapper, 'Detect').trigger('click')
        await flushPromises()

        expect(wrapper.text()).toContain('No INDI server found (stopped at the time limit')
    })

    it('tests only a manual server, and tells each outcome apart', async () => {
        expect(button(mountSection({indi_server_mode: 'auto'}).wrapper, 'Test').attributes('disabled')).toBeDefined()

        const {wrapper} = mountSection({indi_server_mode: 'manual', indi_server_host: 'pi.lan', indi_server_port: 7624})
        const outcomes: [IndiProbeOutcome, string][] = [
            [{kind: 'verified', devices: ['CCD Simulator', 'Mount'], cameras: 1, telescopes: 0}, 'INDI server: CCD Simulator, Mount (1 camera)'],
            [{kind: 'unverified'}, 'no INDI driver answered'],
            [{kind: 'not_indi'}, 'Something other than INDI answered'],
            [{kind: 'unreachable'}, 'Could not reach the server'],
        ]
        for (const [outcome, said] of outcomes) {
            vi.mocked(testIndiServer).mockResolvedValueOnce({host: 'pi.lan', port: 7624, outcome})
            await button(wrapper, 'Test').trigger('click')
            await flushPromises()
            expect(wrapper.get('.indi-test').text()).toContain(said)
        }
        expect(testIndiServer).toHaveBeenCalledWith('pi.lan', 7624)
    })

    it('names telescopes only where they can be used', async () => {
        const said = async (capabilities: Capabilities, cameras: number, telescopes: number) => {
            const {wrapper} = mountSection({indi_server_mode: 'manual'}, createEventStreamStub(), capabilities)
            const outcome: IndiProbeOutcome = {kind: 'verified', devices: ['Mount'], cameras, telescopes}
            vi.mocked(testIndiServer).mockResolvedValueOnce({host: 'pi.lan', port: 7624, outcome})
            await button(wrapper, 'Test').trigger('click')
            await flushPromises()
            return wrapper.get('.indi-test').text()
        }
        expect(await said(DEFAULT_CAPABILITIES, 1, 1)).toContain('(1 camera)')
        expect(await said(DEFAULT_CAPABILITIES, 0, 1)).toContain('(no camera)')
        expect(await said(proCapabilities(), 1, 1)).toContain('(1 camera, 1 telescope)')
        expect(await said(proCapabilities(), 0, 0)).toContain('(no camera or telescope)')
    })

    it.each([
        ['a server typed since', (wrapper: VueWrapper) => type(wrapper, 'new.lan')],
        ['a server picked since', (wrapper: VueWrapper) => pick(wrapper, 'stellarmate.local')],
    ])('drops a late Test answer for the server before %s', async (_, change) => {
        vi.mocked(detectIndiServers).mockResolvedValue(DETECTED)
        let answer: (probe: IndiServerProbe) => void = () => {}
        vi.mocked(testIndiServer).mockReturnValueOnce(new Promise((resolve) => { answer = resolve }))
        const {wrapper, save} = mountSection({indi_server_mode: 'manual', indi_server_host: 'old.lan', indi_server_port: 7624})
        await button(wrapper, 'Detect').trigger('click')
        await flushPromises()
        await button(wrapper, 'Test').trigger('click')

        await change(wrapper)
        expect(save).toHaveBeenCalledOnce()
        answer({host: 'old.lan', port: 7624, outcome: {kind: 'unreachable'}})
        await flushPromises()

        expect(wrapper.find('.indi-test').exists()).toBe(false)
        expect(button(wrapper, 'Test').text()).toBe('Test')
    })

    it('drops a late Test answer once the server changed elsewhere', async () => {
        let answer: (probe: IndiServerProbe) => void = () => {}
        vi.mocked(testIndiServer).mockReturnValueOnce(new Promise((resolve) => { answer = resolve }))
        const {wrapper} = mountSection({indi_server_mode: 'manual', indi_server_host: 'old.lan', indi_server_port: 7624})
        await button(wrapper, 'Test').trigger('click')

        await wrapper.setProps({settings: settings({indi_server_mode: 'manual', indi_server_host: 'new.lan'})})
        answer({host: 'old.lan', port: 7624, outcome: {kind: 'unreachable'}})
        await flushPromises()

        expect(wrapper.find('.indi-test').exists()).toBe(false)
    })

    it('announces the Test and Detect results politely', async () => {
        vi.mocked(detectIndiServers).mockResolvedValue(DETECTED)
        vi.mocked(testIndiServer).mockResolvedValue({host: 'pi.lan', port: 7624, outcome: {kind: 'unreachable'}})
        const {wrapper} = mountSection({indi_server_mode: 'manual', indi_server_host: 'pi.lan'})
        const region = wrapper.get('[role=status]')

        await button(wrapper, 'Detect').trigger('click')
        await button(wrapper, 'Test').trigger('click')
        await flushPromises()

        expect(region.find('.indi-detect').text()).toContain('Found 1 server')
        expect(region.find('.indi-test').text()).toContain('Could not reach the server')
    })

    it('marks the current choice selected in the list', async () => {
        vi.mocked(detectIndiServers).mockResolvedValue(DETECTED)
        const selected = async (wrapper: VueWrapper) => {
            await box(wrapper).trigger('focus')
            return wrapper.findAll('[role=option][aria-selected=true]').map((o) => o.text())
        }

        expect(await selected(mountSection({indi_server_mode: 'off'}).wrapper)).toEqual(['Off'])
        const {wrapper} = mountSection({indi_server_mode: 'manual', indi_server_host: 'stellarmate.local'})
        expect(await selected(wrapper)).toEqual([])
        await button(wrapper, 'Detect').trigger('click')
        await flushPromises()
        expect(await selected(wrapper)).toEqual(['stellarmate.local:76241 camera'])
    })
})

describe('SettingsPanel → INDI server', () => {
    it('sends mode, host and port in one update', async () => {
        const applySettings = vi.fn(async () => settings())
        const wrapper = mountWithDefaults(SettingsPanel, {provide: {settings: settings(), applySettings}})

        const input = wrapper.get<HTMLInputElement>('input[aria-label="INDI server"]')
        await input.trigger('focus')
        await input.setValue('pi.lan:7625')
        await input.trigger('keydown', {key: 'Enter'})
        await flushPromises()

        expect(applySettings).toHaveBeenCalledExactlyOnceWith({
            indi_server_mode: 'manual', indi_server_host: 'pi.lan', indi_server_port: 7625,
        })
    })
})
