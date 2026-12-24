import {defineComponent, nextTick, ref} from 'vue'
import {mount} from '@vue/test-utils'
import {contextProvides} from './appContext'
import {useGuideOverlay} from './useGuideOverlay'
import {NO_MOUNT} from './events/mountEvents'
import {createEventStreamStub} from '../test/eventStream'
import {camera, catalogEntry, clientDirection} from '../test/fixtures'

const RUN = {phase: 'slewing', correction: 0, max_corrections: 3, remaining_deg: 12} as const

function overlay(stream: Parameters<typeof createEventStreamStub>[0], showsGuide = ref(false)) {
    let result: ReturnType<typeof useGuideOverlay> | undefined
    const View = defineComponent(() => {
        result = useGuideOverlay({dimensions: {width: 0, height: 0}, showsGuide})
        return () => null
    })
    mount(View, {
        global: {
            provide: contextProvides({
                eventStream: createEventStreamStub(stream),
                mainCamera: ref(camera({name: 'Main Cam'})),
                guideCamera: ref(camera({name: 'Guide Cam', role: 'guide', info: {max_width: 1920, max_height: 1080}})),
            }),
        },
    })
    return result!
}

describe('useGuideOverlay', () => {
    it('shows the arrow for a target once there is something to say about it', () => {
        const currentTarget = catalogEntry()
        expect(overlay({pushDirection: clientDirection()}).showArrow.value).toBe(false)
        expect(overlay({currentTarget}).showArrow.value).toBe(false)
        expect(overlay({currentTarget, pushDirection: clientDirection()}).showArrow.value).toBe(true)
        expect(overlay({currentTarget, mount: {...NO_MOUNT, run: RUN}}).showArrow.value).toBe(true)
        expect(overlay({
            currentTarget,
            plateSolving: {inProgress: true, targetName: null, stage: null, lastResult: null},
        }).showArrow.value).toBe(true)
    })

    it('describes the camera on screen, naming the one the direction came from when it is another', async () => {
        const showsGuide = ref(false)
        const {arrowProps} = overlay({pushDirection: clientDirection({solvedCamera: 'Guide Cam'})}, showsGuide)
        expect(arrowProps.value).toMatchObject({
            frame: {width: 3008, height: 3008},
            otherCamera: {name: 'Guide Cam', connected: true},
        })

        showsGuide.value = true
        await nextTick()
        expect(arrowProps.value).toMatchObject({frame: {width: 1920, height: 1080}, otherCamera: null})
    })

    it('tells the trouble of the camera on screen only', () => {
        const cameraTrouble = {role: 'guide', text: 'Reconnecting…'} as const
        expect(overlay({cameraTrouble}).troubleText.value).toBeNull()
        expect(overlay({cameraTrouble}, ref(true)).troubleText.value).toBe('Reconnecting…')
    })
})
