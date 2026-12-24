/** Stand-ins for what the two image views are built on: the stream and the renderers. */
import {ref, shallowRef} from 'vue'
import {vi} from 'vitest'
import type {FrameData, FrameSize, ImageStream} from '../composables/useImageStream'
import type {RendererBackend, WebGLRenderer} from '../composables/useWebGLRenderer'
import type {Canvas2DRenderer} from '../composables/useCanvas2DRenderer'

/** A connected stream that has sent nothing yet. */
export function createMockImageStream() {
    return {
        connected: ref(true),
        error: ref<string | null>(null),
        frameData: shallowRef<FrameData | null>(null),
        dimensions: ref<FrameSize>({width: 0, height: 0}),
        frameNumber: ref(0),
        fps: ref(0),
        decodeError: ref<string | null>(null),
        isJpeg: ref(false),
        isDynamicJpeg: false,
        connect: vi.fn(),
        disconnect: vi.fn(),
        clearFrameData: vi.fn(),
    } satisfies ImageStream
}

export function createMockWebGLRenderer() {
    return {
        backend: ref<RendererBackend>('webgl2-8bit'),
        init: vi.fn<WebGLRenderer['init']>(() => true),
        render: vi.fn<WebGLRenderer['render']>(() => true), // drew, as a live context does
        maxSourceEdge: vi.fn(() => Infinity),
        cleanup: vi.fn(),
    } satisfies WebGLRenderer
}

export function createMockCanvas2DRenderer() {
    return {
        backend: ref<RendererBackend>('canvas2d'),
        init: vi.fn<Canvas2DRenderer['init']>(() => false),
        render: vi.fn<Canvas2DRenderer['render']>(() => true),
        maxSourceEdge: vi.fn(() => Infinity),
        cleanup: vi.fn(),
    } satisfies Canvas2DRenderer
}
