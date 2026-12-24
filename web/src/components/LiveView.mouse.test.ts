import {describe, it, expect, vi, beforeEach, afterEach} from 'vitest'
import {nextTick} from 'vue'
import {setupMocks, mountLiveView, createMockFrameData} from '../test/liveView'
import type {Mocks} from '../test/liveView'

describe('LiveView - Mouse Interactions', () => {
    let mocks: Mocks

    beforeEach(() => {
        mocks = setupMocks()
    })

    afterEach(() => {
        vi.restoreAllMocks()
    })

    it('updates cursor to grabbing on mousedown', async () => {
        mocks.mockImageStream.frameData.value = createMockFrameData(2, 2)
        mocks.mockImageStream.dimensions.value = {width: 2, height: 2}
        const wrapper = mountLiveView()

        await nextTick()

        const liveView = wrapper.find('.live-view')
        await liveView.trigger('mousedown', {button: 0})

        const canvas = wrapper.find<HTMLCanvasElement>('.live-canvas')
        expect(canvas.element.style.cursor).toBe('grabbing')
    })

    it('handles wheel event for zoom', async () => {
        mocks.mockImageStream.frameData.value = createMockFrameData(2, 2)
        mocks.mockImageStream.dimensions.value = {width: 2, height: 2}
        const wrapper = mountLiveView()

        await nextTick()

        const liveView = wrapper.find('.live-view')

        // Zoom in (negative deltaY)
        await liveView.trigger('wheel', {deltaY: -100, preventDefault: vi.fn()})

        expect(wrapper.find<HTMLElement>('.live-canvas').element.style.transform).toContain('scale(1.1)')
    })
})

