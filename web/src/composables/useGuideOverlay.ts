import {computed, toValue} from 'vue'
import type {MaybeRefOrGetter} from 'vue'
import {useEventStreamContext, useGuideCamera, useMainCamera, useSettings} from './appContext'
import {useDisplayedFov, useDisplayedFrame, useOtherSolvedCamera} from './useDisplayedFov'
import {useSolveIndicator} from './useSolveIndicator'
import type {FrameSize} from './useImageStream'

/**
 * What Push-To, a GoTo and a camera in trouble draw over a picture, the same on `/` and the
 * viewer pages: `GuideArrow`'s props but for the image's box, which is the view's to know.
 */
export function useGuideOverlay({dimensions, showsGuide}: {
    /** The streamed frame's size. */
    dimensions: MaybeRefOrGetter<FrameSize>
    /** Whether the picture is the guide camera's. */
    showsGuide: MaybeRefOrGetter<boolean>
}) {
    const eventStream = useEventStreamContext()
    const settings = useSettings()
    const mainCamera = useMainCamera()
    const guideCamera = useGuideCamera()

    const camera = computed(() => (toValue(showsGuide) ? guideCamera.value : mainCamera.value))
    const direction = computed(() => eventStream?.pushDirection.value ?? null)
    const goto = computed(() => eventStream?.mount.value.run ?? null)
    const {solving, stage: solveStage} = useSolveIndicator(() => eventStream?.plateSolving.value ?? null)
    const fovDeg = useDisplayedFov(camera, settings, direction)
    const frame = useDisplayedFrame(dimensions, camera)
    const otherCamera = useOtherSolvedCamera(camera, direction, () => [mainCamera.value, guideCamera.value])

    // While a target's first solve or a slew runs there is no direction yet, only what goes on.
    const showArrow = computed(() =>
        (eventStream?.currentTarget.value ?? null) !== null
        && (direction.value !== null || solving.value || goto.value !== null))

    const arrowProps = computed(() => ({
        direction: direction.value,
        frame: frame.value,
        fovDeg: fovDeg.value,
        otherCamera: otherCamera.value,
        solving: solving.value,
        solveStage: solveStage.value,
        goto: goto.value,
    }))

    /** Why no frame comes, while recovery works on the camera on screen. */
    const troubleText = computed(() => {
        const trouble = eventStream?.cameraTrouble.value
        return trouble && trouble.role === (toValue(showsGuide) ? 'guide' : 'main') ? trouble.text : null
    })

    return {showArrow, arrowProps, troubleText}
}
