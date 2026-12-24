import {ref, computed} from 'vue'
import {FIT_MARGIN, MIN_PINCH_SPREAD_PX, ZOOM_LIMITS} from '../constants'
import {useFullscreen} from './useFullscreen'
import type {FullscreenOptions} from './useFullscreen'
import {createPinch} from '../utils/pinch'
import {clamp, fitScale} from '../utils/viewGeometry'
import type {Point, Touches} from '../utils/viewGeometry'

/** What a gesture reads of an event's touches: `TouchList`, or a test's stand-in. */
export type GestureTouches = Touches

/** What a pan or pinch reads of a touch event. */
export interface TouchGesture {
    touches: GestureTouches
}

/** A pan and zoom: `transform: translate(position) scale(scale)` about the canvas centre. */
export interface View {
    scale: number
    position: {x: number; y: number}
}

export interface PanZoomOptions extends FullscreenOptions {
    /** The scale the whole image fits at, `null` before a frame; zoom is bounded relative to it. */
    fitScale?: () => number | null
    /**
     * Where, in client coordinates, the untranslated canvas centre sits. With it, a pinch zooms
     * about the point between the fingers and the wheel about the pointer; without, about the
     * canvas centre.
     */
    viewCentre?: () => Point | null
}

/**
 * Pan and zoom interaction composable for canvas-based views.
 *
 * The fullscreen half of `options` is forwarded to [`useFullscreen`], which owns it — the
 * eyepiece view needs that half without any of the pan/zoom state.
 */
export function usePanZoom(options: PanZoomOptions = {}) {
    const scale = ref(1)
    const position = ref<View['position']>({x: 0, y: 0})
    const isDragging = ref(false)
    const dragStart = ref({x: 0, y: 0})
    const {isFullscreen, toggleFullscreen, handleFullscreenChange} = useFullscreen(options)

    // Anchored on the view it started from, and where the untranslated canvas centre was then.
    const pinch = createPinch(MIN_PINCH_SPREAD_PX, () => ({
        view: currentView(),
        viewCentre: options.viewCentre?.() ?? null,
    }))

    const canvasStyle = computed(() => ({
        transform: `translate(${position.value.x}px, ${position.value.y}px) scale(${scale.value})`,
        cursor: isDragging.value ? 'grabbing' : 'grab',
    }))

    function currentView(): View {
        return {scale: scale.value, position: position.value}
    }

    /**
     * Bounds a zoom from `from`. The bounds widen to take in `from` itself, so a view left
     * outside them (the container grew, a crop reframed it) moves on smoothly instead of
     * jumping to them on the next gesture.
     */
    function clampScale(value: number, from = scale.value) {
        const fit = options.fitScale?.() ?? 1
        const min = Math.min(fit * ZOOM_LIMITS.minOfFit, from)
        const max = Math.max(ZOOM_LIMITS.max, fit, from)
        return clamp(value, min, max)
    }

    /**
     * Zooms `base` to `next`, moving the image point that was under `from` to `to`; without
     * the canvas `centre`, about the canvas centre.
     */
    function zoomAbout(next: number, from: Point, to: Point, base: View, centre = options.viewCentre?.() ?? null) {
        scale.value = next
        if (!centre) return
        const k = next / base.scale
        position.value = {
            x: to.x - centre.x - (from.x - centre.x - base.position.x) * k,
            y: to.y - centre.y - (from.y - centre.y - base.position.y) * k,
        }
    }

    function handleWheel(e: Pick<WheelEvent, 'deltaY' | 'clientX' | 'clientY' | 'preventDefault'>) {
        e.preventDefault()
        // A sideways trackpad swipe: nothing asked to zoom.
        if (e.deltaY === 0) return
        const delta = e.deltaY > 0 ? ZOOM_LIMITS.wheelZoomOut : ZOOM_LIMITS.wheelZoomIn
        const pointer = {x: e.clientX, y: e.clientY}
        zoomAbout(clampScale(scale.value * delta), pointer, pointer, currentView())
    }

    function startDrag(x: number, y: number) {
        isDragging.value = true
        dragStart.value = {x: x - position.value.x, y: y - position.value.y}
    }

    function handleMouseDown(e: Pick<MouseEvent, 'button' | 'clientX' | 'clientY'>) {
        if (e.button !== 0) return
        startDrag(e.clientX, e.clientY)
    }

    function handleMouseMove(e: Pick<MouseEvent, 'clientX' | 'clientY'>) {
        if (!isDragging.value) return
        position.value = {
            x: e.clientX - dragStart.value.x,
            y: e.clientY - dragStart.value.y,
        }
    }

    function handleMouseUp() {
        isDragging.value = false
    }

    function startPinch(touches: GestureTouches) {
        isDragging.value = false
        pinch.start(touches)
    }

    function handleTouchStart(e: TouchGesture) {
        if (e.touches.length === 2) {
            startPinch(e.touches)
        } else if (e.touches.length === 1) {
            startDrag(e.touches[0].clientX, e.touches[0].clientY)
        }
    }

    function handleTouchMove(e: TouchGesture) {
        if (e.touches.length === 2) {
            isDragging.value = false
            const move = pinch.move(e.touches)
            if (!move) return
            const {view, viewCentre} = move.view
            zoomAbout(clampScale(view.scale * move.ratio, view.scale), move.from, move.to, view, viewCentre)
        } else if (e.touches.length === 1 && isDragging.value) {
            position.value = {
                x: e.touches[0].clientX - dragStart.value.x,
                y: e.touches[0].clientY - dragStart.value.y,
            }
        }
    }

    /** `e.touches` are the fingers still down: a pinch losing one carries on as a pan from here. */
    function handleTouchEnd(e: TouchGesture) {
        pinch.end()
        isDragging.value = false
        if (e.touches.length === 2) {
            startPinch(e.touches)
        } else if (e.touches.length === 1) {
            startDrag(e.touches[0].clientX, e.touches[0].clientY)
        }
    }

    function handleTouchCancel() {
        pinch.end()
        isDragging.value = false
    }

    /** The buttons zoom about the middle of the view, as the wheel does about the pointer. */
    function zoomAtViewCentre(factor: number) {
        const centre = options.viewCentre?.() ?? null
        const middle = centre ?? {x: 0, y: 0}
        zoomAbout(clampScale(scale.value * factor), middle, middle, currentView(), centre)
    }

    function zoomIn() {
        zoomAtViewCentre(ZOOM_LIMITS.zoomInFactor)
    }

    function zoomOut() {
        zoomAtViewCentre(ZOOM_LIMITS.zoomOutFactor)
    }

    function resetView() {
        pinch.end()
        scale.value = 1
        position.value = {x: 0, y: 0}
    }

    function fitToView(
        containerRect: Pick<DOMRect, 'width' | 'height'> | null | undefined,
        canvasWidth: number | null | undefined,
        canvasHeight: number | null | undefined,
    ) {
        if (!containerRect || !canvasWidth || !canvasHeight) return

        // A pinch under way re-anchors on its next move rather than undoing the fit.
        pinch.end()
        scale.value = fitScale(containerRect, canvasWidth, canvasHeight, FIT_MARGIN)
        position.value = {x: 0, y: 0}
    }

    return {
        scale,
        position,
        isDragging,
        isFullscreen,
        canvasStyle,
        handleWheel,
        handleMouseDown,
        handleMouseMove,
        handleMouseUp,
        handleTouchStart,
        handleTouchMove,
        handleTouchEnd,
        handleTouchCancel,
        zoomIn,
        zoomOut,
        resetView,
        fitToView,
        toggleFullscreen,
        handleFullscreenChange,
    }
}
