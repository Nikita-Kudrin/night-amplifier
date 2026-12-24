import type {Ref} from 'vue'
import type {GroupApply, GroupFields, WholeGroup} from '../utils/settings'
import type {Settings, UpdateSettingsRequest} from './api.types'

type InFlight = {[G in WholeGroup]?: GroupFields<G>}

/**
 * Writes to the groups the server replaces whole (`WHOLE_GROUPS`), for the settings panel,
 * whose `mirror` holds each complete.
 *
 * `write(group, fields)` sends the fields a section changed over the mirror's copy: a
 * section's own copy may be stale, and reverted another section's field. `overlay(settings)`
 * lays the fields still in flight over settings just read, which may be the answer to an
 * earlier write: without it the next write sent the group with the later edit undone.
 */
export function useGroupWrites(
    mirror: Ref<Settings>,
    save: (patch: UpdateSettingsRequest) => Promise<void>,
) {
    const inFlight: InFlight = {}
    const pending: Partial<Record<WholeGroup, number>> = {}

    function overlay(settings: Settings): Settings {
        for (const [group, fields] of Object.entries(inFlight)) Object.assign(settings[group as WholeGroup], fields)
        return settings
    }

    async function write(...[group, fields]: GroupApply) {
        const whole = {...mirror.value[group], ...fields}
        // Typed per group by `GroupApply`; the compiler sees only a union of groups here.
        Object.assign(mirror.value, {[group]: whole})
        Object.assign(inFlight, {[group]: {...inFlight[group], ...fields}})
        pending[group] = (pending[group] ?? 0) + 1
        try {
            await save({[group]: {...whole}})
        } finally {
            pending[group]--
            if (!pending[group]) delete inFlight[group]
        }
    }

    return {overlay, write}
}
