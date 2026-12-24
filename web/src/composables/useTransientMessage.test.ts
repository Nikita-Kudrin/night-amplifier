import {afterEach, beforeEach, describe, expect, it, vi} from 'vitest'
import {effectScope} from 'vue'
import {TRANSIENT_MESSAGE_MS, useTransientMessage} from './useTransientMessage'

describe('useTransientMessage', () => {
    beforeEach(() => {
        vi.useFakeTimers()
    })
    afterEach(() => {
        vi.useRealTimers()
    })

    it('clears itself', () => {
        const {message, show} = useTransientMessage()
        show('No guide camera is connected')
        expect(message.value).toBe('No guide camera is connected')

        vi.advanceTimersByTime(TRANSIENT_MESSAGE_MS)
        expect(message.value).toBeNull()
    })

    it('gives a second message its full time', () => {
        const {message, show} = useTransientMessage(1000)
        show('first')
        vi.advanceTimersByTime(900)
        show('second')
        vi.advanceTimersByTime(900)
        expect(message.value).toBe('second')
        vi.advanceTimersByTime(100)
        expect(message.value).toBeNull()
    })

    it('clears early, and leaves no timer behind its scope', () => {
        const scope = effectScope()
        const {message, show, clear} = scope.run(() => useTransientMessage())!
        show('first')
        clear()
        expect(message.value).toBeNull()
        expect(vi.getTimerCount()).toBe(0)

        show('second')
        scope.stop()
        expect(vi.getTimerCount()).toBe(0)
    })
})
