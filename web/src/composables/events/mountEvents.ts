import {computed, ref} from 'vue'
import type {GotoOutcome, MountStatus} from '../api.types'
import type {EventHandlers} from './handlers'

/** No telescope: what a page shows before the server's first word, and in Community. */
export const NO_MOUNT: Readonly<MountStatus> = Object.freeze({
    link: 'disconnected',
    device: null,
    can_slew: false,
    parked: false,
    needs_site: false,
    position: null,
    run: null,
    outcome: null,
    notice: null,
})

/** How a GoTo ended, in a few words; `null` for one the observer stopped. */
export function outcomeText(outcome: GotoOutcome): string | null {
    switch (outcome.kind) {
        case 'centred': return 'Target centred'
        case 'arrived': return `Telescope arrived, ${outcome.reason}`
        case 'off_target': return `Off target by ${outcome.error_deg.toFixed(1)}\u00b0: ${outcome.reason}`
        case 'failed': return outcome.reason
        case 'stopped': return null
    }
}

/**
 * The telescope mount: its connection, where it points and the GoTo under way. A value topic
 * like Push-To's: a page opened in the middle of a slew shows it, and how to stop it.
 */
export function createMountEvents() {
    const mount = ref<MountStatus>({...NO_MOUNT})
    // The outcome the observer dismissed: the server restates it with every later status.
    const dismissed = ref<string | null>(null)

    const isSlewing = computed(() => mount.value.run?.phase === 'slewing')
    const isGoingTo = computed(() => mount.value.run !== null)
    const outcomeKey = computed(() => (mount.value.outcome ? JSON.stringify(mount.value.outcome) : null))
    /** The last GoTo's outcome, until dismissed. */
    const gotoOutcome = computed(() => (outcomeKey.value === dismissed.value ? null : mount.value.outcome))

    function dismissGotoOutcome() {
        dismissed.value = outcomeKey.value
    }

    const handlers = {
        mount_status({status}) {
            // A new run, or a pick refused before one: the same outcome again is news again.
            if (status.run || !status.outcome) dismissed.value = null
            mount.value = status
        },
    } satisfies EventHandlers

    return {handlers, state: {mount, isSlewing, isGoingTo, gotoOutcome, dismissGotoOutcome}}
}
