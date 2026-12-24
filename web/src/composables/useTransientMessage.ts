import {readonly, ref} from 'vue'
import {useTimeouts} from './useTimeouts'

/** How long a message over the image stays up: long enough to read, gone before the next try. */
export const TRANSIENT_MESSAGE_MS = 4000

/**
 * One message that clears itself, for a view whose image leaves no room for a banner to
 * dismiss. A newer message replaces the one showing and gets its full time.
 */
export function useTransientMessage(ms = TRANSIENT_MESSAGE_MS) {
    const message = ref<string | null>(null)
    const {later, clearAll} = useTimeouts()

    function clear() {
        clearAll()
        message.value = null
    }

    function show(text: string) {
        clear()
        message.value = text
        later(clear, ms)
    }

    return {message: readonly(message), show, clear}
}
