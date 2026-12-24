import {
    MockWebSocket,
    RGB8_BYTES_PER_PIXEL,
    createTestContextWithoutTimers,
    cleanupTestContextWithoutTimers,
    getWebSocket,
    openWebSocket,
    waitForAsyncProcessing,
    suppressConsoleErrors,
    createTestFrame,
    createRgb8Lz4Buffer,
    createInvalidMagicBuffer,
    setupGlobalWebSocketMock,
} from '../test/webSocket'

setupGlobalWebSocketMock()

import {nextTick, ref} from 'vue'
import type {MaybeRefOrGetter} from 'vue'
import {IMAGE_LIVENESS_MS, NO_FRAME, useImageStream as originalUseImageStream} from './useImageStream'
import {RGB8_CHUNKED_MAGIC, SA09_CHUNK_DESCRIPTOR_SIZE, SA09_HEADER_SIZE} from '../utils/frameDecoder'
import type {ImageStream, ImageStreamOptions} from './useImageStream'
import {WS_RECONNECT} from '../constants'
import { mount } from '@vue/test-utils'
import type { VueWrapper } from '@vue/test-utils'

let currentApp: VueWrapper | null = null;
function useImageStream(options?: ImageStreamOptions): ImageStream {
    let result: ImageStream | undefined;
    currentApp = mount({
        setup() {
            result = originalUseImageStream(options)
            return () => {}
        }
    })
    if (!result) throw new Error('setup never ran')
    return result
}

/** The frame on screen as RGB8 pixels; fails the test on a JPEG blob or none. */
function pixels(stream: ImageStream): Uint8Array {
    const frame = stream.frameData.value
    if (!(frame instanceof Uint8Array)) throw new Error(`expected RGB8 pixels, not ${frame}`)
    return frame
}

describe('useImageStream', () => {
    beforeEach(createTestContextWithoutTimers)
    afterEach(() => {
        cleanupTestContextWithoutTimers()
        if (currentApp) {
            currentApp.unmount()
            currentApp = null
        }
    })

    // The server sizes every frame from its Streaming Resolution settings, so a stream
    // socket has nothing to tell it. Reports from older builds are ignored server-side,
    // but none may be sent: not on open, not after a reconnect, on no endpoint.
    describe('no viewport negotiation', () => {
        for (const endpoint of ['/ws/stream', '/ws/guest', '/ws/eyepiece']) {
            it(`sends nothing on open or reconnect to ${endpoint}`, async () => {
                const stream = useImageStream({endpoint})
                expect(stream).not.toHaveProperty('sendResolution')

                await openWebSocket()
                expect(MockWebSocket.lastSent).toBeNull()

                getWebSocket().simulateClose()
                await openWebSocket()
                expect(MockWebSocket.lastSent).toBeNull()
            })
        }
    })

    // One lossless frame on weak Wi-Fi outlasted the events socket's minute, which cut the
    // socket mid-frame, over and over: an image socket waits far longer, but not forever.
    it('keeps a silent socket through a slow frame, and drops it once that is all it does', async () => {
        vi.useFakeTimers()
        try {
            const {connected} = useImageStream({endpoint: '/ws/eyepiece'})
            await openWebSocket()
            const ping = WS_RECONNECT.pingInterval

            vi.advanceTimersByTime(ping + 2 * ping)
            expect(connected.value).toBe(true)
            vi.advanceTimersByTime(IMAGE_LIVENESS_MS)

            expect(connected.value).toBe(false)
        } finally {
            vi.useRealTimers()
        }
    })

    it('hands out a frame that says whether it is pixels or a JPEG', () => {
        expectTypeOf<ImageStream['frameData']['value']>().toEqualTypeOf<Uint8Array | Blob | null>()
        expectTypeOf<ImageStreamOptions['endpoint']>().toEqualTypeOf<MaybeRefOrGetter<string> | undefined>()
    })

    // The decoder follows the socket path exactly: a `/ws/eyepiece_*` JPEG route added
    // later must not be read as lossless because it shares the prefix.
    for (const [endpoint, jpeg] of [
        ['/ws/stream', true],
        ['/ws/stream?source=guide', true],
        ['/ws/guest', true],
        ['/ws/eyepiece', false],
        ['/ws/eyepiece?source=guide', false],
        ['/ws/eyepiece_other', true],
    ] as const) {
        it(`decodes ${endpoint} as ${jpeg ? 'JPEG' : 'lossless'}`, () => {
            expect(useImageStream({endpoint}).isDynamicJpeg).toBe(jpeg)
        })
    }

    it('connects to /ws/stream', () => {
        useImageStream()

        expect(MockWebSocket.instances).toHaveLength(1)
        expect(getWebSocket().url).toContain('/ws/stream')
    })

    describe('frame decoding', () => {
        it('decodes valid RGB8+LZ4 ArrayBuffer message', async () => {
            const stream = useImageStream()
            const {frameData, dimensions, frameNumber, decodeError} = stream

            await openWebSocket()
            getWebSocket().simulateMessage(createTestFrame(2, 2))
            await waitForAsyncProcessing()

            expect(decodeError.value).toBe(null)
            expect(dimensions.value).toEqual({width: 2, height: 2})
            expect(frameNumber.value).toBe(1)
            expect(frameData.value).not.toBe(null)
            expect(pixels(stream).length).toBe(2 * 2 * 3) // 3 bytes per pixel
        })

        // A Blob was read back into an ArrayBuffer: one more copy of every frame.
        it('asks for frames as ArrayBuffers', () => {
            useImageStream({endpoint: '/ws/eyepiece'})

            expect(getWebSocket().binaryType).toBe('arraybuffer')
        })

        it('increments frameNumber for each successful decode', async () => {
            const {frameNumber} = useImageStream()

            await openWebSocket()

            for (let i = 1; i <= 3; i++) {
                getWebSocket().simulateMessage(createTestFrame())
                await waitForAsyncProcessing()
                expect(frameNumber.value).toBe(i)
            }
        })

        it('updates dimensions when frame size changes', async () => {
            const {dimensions} = useImageStream()

            await openWebSocket()

            getWebSocket().simulateMessage(createTestFrame(2, 2))
            await waitForAsyncProcessing()
            expect(dimensions.value).toEqual({width: 2, height: 2})
        })

        // The viewer sockets switch camera in place; with nothing from the new one yet,
        // the server says so rather than leave the old camera's picture up as its own.
        it('drops the picture on no_frame', async () => {
            const {frameData, dimensions} = useImageStream({endpoint: '/ws/eyepiece'})

            await openWebSocket()
            getWebSocket().simulateMessage(createTestFrame(2, 2))
            await waitForAsyncProcessing()
            expect(frameData.value).not.toBe(null)

            getWebSocket().simulateMessage(NO_FRAME)
            await waitForAsyncProcessing()

            expect(frameData.value).toBe(null)
            expect(dimensions.value).toEqual({width: 0, height: 0})
        })

        it('does not let a frame waiting to decode land after no_frame', async () => {
            const {frameData} = useImageStream({endpoint: '/ws/eyepiece'})

            await openWebSocket()
            getWebSocket().simulateMessage(createTestFrame(2, 2))
            getWebSocket().simulateMessage(NO_FRAME)
            await waitForAsyncProcessing()

            expect(frameData.value).toBe(null)
        })

        it('shows the next camera\'s frame after no_frame', async () => {
            const {dimensions} = useImageStream({endpoint: '/ws/eyepiece'})

            await openWebSocket()
            getWebSocket().simulateMessage(NO_FRAME)
            getWebSocket().simulateMessage(createTestFrame(4, 2))
            await waitForAsyncProcessing()

            expect(dimensions.value).toEqual({width: 4, height: 2})
        })

        // Decoding every frame the page fell behind on kept it behind, each one decoded
        // and uploaded only to be replaced.
        it('decodes only the newest of the frames that queued up', async () => {
            const stream = useImageStream({endpoint: '/ws/eyepiece'})
            await openWebSocket()

            getWebSocket().simulateMessage(createTestFrame(2, 2, 10))
            getWebSocket().simulateMessage(createTestFrame(4, 2, 20))
            getWebSocket().simulateMessage(createTestFrame(2, 4, 30))
            await waitForAsyncProcessing()

            expect(stream.frameNumber.value).toBe(1)
            expect(stream.dimensions.value).toEqual({width: 2, height: 4})
            expect(pixels(stream)).toEqual(new Uint8Array(2 * 4 * 3).fill(30))
        })

        // One that arrives while the source switches (the live view's Guide toggle) or the
        // socket closes belongs to what was just left.
        describe('a frame waiting across a clear', () => {
            it('drops a frame of the old source', async () => {
                const source = ref('/ws/eyepiece')
                const {frameData} = useImageStream({endpoint: () => source.value})
                await openWebSocket()
                getWebSocket().simulateMessage(createTestFrame(2, 2))

                source.value = '/ws/eyepiece?source=guide'
                await nextTick()
                await waitForAsyncProcessing()

                expect(frameData.value).toBe(null)
            })

            it('drops a frame of a socket that closed', async () => {
                const {frameData} = useImageStream({endpoint: '/ws/eyepiece'})
                await openWebSocket()
                getWebSocket().simulateMessage(createTestFrame(2, 2))

                getWebSocket().simulateClose()
                await waitForAsyncProcessing()

                expect(frameData.value).toBe(null)
            })
        })

        // A new array a frame was 27 MB of garbage per 3008x3008 frame on the kiosk; the
        // renderer may draw the frame on screen again while the next one decodes.
        describe('pixel buffers', () => {
            /** A 2x2 frame whose one stripe holds 6 of its 12 bytes: it fails after writing pixels. */
            function shortFrame() {
                const block = [0x60, 7, 7, 7, 7, 7, 7]
                const payload = SA09_CHUNK_DESCRIPTOR_SIZE + block.length
                const bytes = new Uint8Array(SA09_HEADER_SIZE + payload)
                const view = new DataView(bytes.buffer)
                const words = [RGB8_CHUNKED_MAGIC, 2, 2, payload, 1, block.length, 12]
                words.forEach((word, i) => view.setUint32(i * 4, word, true))
                bytes.set(block, SA09_HEADER_SIZE + SA09_CHUNK_DESCRIPTOR_SIZE)
                return bytes.buffer
            }

            async function show(stream: ImageStream, buffer: ArrayBuffer) {
                getWebSocket().simulateMessage(buffer)
                await waitForAsyncProcessing()
                return stream.frameData.value
            }

            it('decodes into two buffers in turn, never the one on screen', async () => {
                const stream = useImageStream({endpoint: '/ws/eyepiece'})
                await openWebSocket()

                const first = await show(stream, createTestFrame(2, 2, 1))
                const second = await show(stream, createTestFrame(2, 2, 2))
                const third = await show(stream, createTestFrame(2, 2, 3))

                expect(second).not.toBe(first)
                expect(third).toBe(first)
                expect(first).toEqual(new Uint8Array(12).fill(3))
                expect(second).toEqual(new Uint8Array(12).fill(2))
            })

            it('leaves the frame on screen alone when the next one fails to decode', async () => {
                const stream = useImageStream({endpoint: '/ws/eyepiece'})
                const consoleSpy = suppressConsoleErrors()
                await openWebSocket()
                const shown = await show(stream, createTestFrame(2, 2, 1))

                await show(stream, shortFrame())
                const next = await show(stream, createTestFrame(2, 2, 3))

                expect(stream.decodeError.value).toBe(null)
                expect(next).not.toBe(shown)
                expect(shown).toEqual(new Uint8Array(12).fill(1))
                expect(next).toEqual(new Uint8Array(12).fill(3))
                consoleSpy.mockRestore()
            })

            it('takes buffers of the new size when the frame size changes', async () => {
                const stream = useImageStream({endpoint: '/ws/eyepiece'})
                await openWebSocket()
                await show(stream, createTestFrame(2, 2))

                await show(stream, createTestFrame(4, 2, 9))

                expect(pixels(stream)).toEqual(new Uint8Array(4 * 2 * 3).fill(9))
            })
        })

        it('ignores non-binary messages', async () => {
            const {frameData, frameNumber} = useImageStream()

            await openWebSocket()
            getWebSocket().simulateMessage('text message')
            await waitForAsyncProcessing()

            expect(frameData.value).toBe(null)
            expect(frameNumber.value).toBe(0)
        })
    })

    describe('error handling', () => {
        it('sets decodeError for invalid magic number', async () => {
            const {decodeError, frameData} = useImageStream()
            const consoleSpy = suppressConsoleErrors()

            await openWebSocket()
            getWebSocket().simulateMessage(createInvalidMagicBuffer())
            await waitForAsyncProcessing()

            expect(decodeError.value).toBe('Failed to decode frame')
            expect(frameData.value).toBe(null)
            expect(consoleSpy).toHaveBeenCalled()

            consoleSpy.mockRestore()
        })

        it('sets decodeError for buffer too small', async () => {
            const {decodeError} = useImageStream()
            const consoleSpy = suppressConsoleErrors()

            await openWebSocket()
            getWebSocket().simulateMessage(new ArrayBuffer(10))
            await waitForAsyncProcessing()

            expect(decodeError.value).toBe('Failed to decode frame')

            consoleSpy.mockRestore()
        })

        it('clears decodeError on successful decode after error', async () => {
            const {decodeError} = useImageStream()
            const consoleSpy = suppressConsoleErrors()

            await openWebSocket()

            getWebSocket().simulateMessage(new ArrayBuffer(5))
            await waitForAsyncProcessing()
            expect(decodeError.value).toBe('Failed to decode frame')

            getWebSocket().simulateMessage(createTestFrame())
            await waitForAsyncProcessing()
            expect(decodeError.value).toBe(null)

            consoleSpy.mockRestore()
        })
    })

    describe('pixel data integrity', () => {
        it('preserves RGB8 pixel data correctly', async () => {
            const stream = useImageStream()
            const {frameData, dimensions} = stream

            const width = 4
            const height = 4
            const pixelData = new Uint8Array(width * height * RGB8_BYTES_PER_PIXEL)
            pixelData.fill(0)

            const buffer = createRgb8Lz4Buffer(width, height, pixelData)

            await openWebSocket()
            getWebSocket().simulateMessage(buffer)
            await waitForAsyncProcessing()

            expect(frameData.value).not.toBe(null)
            expect(dimensions.value).toEqual({width, height})
            expect(pixels(stream).length).toBe(width * height * 3) // 3 bytes per pixel
        })
    })
})
