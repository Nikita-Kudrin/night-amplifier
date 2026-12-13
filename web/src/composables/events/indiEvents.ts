import {ref} from 'vue'
import type {IndiDetectionStatus} from '../api.events'
import type {EventHandlers} from './handlers'

/**
 * What automatic INDI server detection is doing, or last did. A value topic: every sync
 * restates it, so a page opened mid-detection still shows the search.
 */
export function createIndiEvents() {
    const indiDetection = ref<IndiDetectionStatus>({state: 'idle'})

    const handlers = {
        indi_detection({status}) {
            indiDetection.value = status
        },
    } satisfies EventHandlers

    return {handlers, state: {indiDetection}}
}
