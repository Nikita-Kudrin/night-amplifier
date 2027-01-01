import type {DeepReadonly, Ref} from 'vue'
import type {GroupApply, GroupFields, WholeGroup} from '../utils/settings'
import {settingsMirror} from '../utils/settings'
import type {Settings, UpdateSettingsRequest} from './api.types'

type InFlight = {[G in WholeGroup]?: GroupFields<G>}

/**
 * Writes to the groups the server replaces whole (`WHOLE_GROUPS`), for the settings panel,
 * whose `mirror` holds each complete, following `server` (its settings as last read).
 *
 * `write(group, fields)` sends the fields a section changed over the mirror's copy: a
 * section's own copy may be stale, and reverted another section's field. `follow()` lays
 * the fields still in flight over the server's settings, which may be the answer to an
 * earlier write: without it the next write sent the group with the later edit undone. Once
 * a group's writes have settled, the mirror is read again: the answer came while the edit
 * was laid over it, so a value the server clamped or refused stayed shown as sent.
 */
export function useGroupWrites(
    mirror: Ref<Settings>,
    server: Readonly<Ref<DeepReadonly<Settings> | null | undefined>>,
    save: (patch: UpdateSettingsRequest) => Promise<void>,
) {
    const inFlight: InFlight = {}
    const pending: Partial<Record<WholeGroup, number>> = {}

    function follow() {
        const settings = settingsMirror(server.value)
        for (const [group, fields] of Object.entries(inFlight)) Object.assign(settings[group as WholeGroup], fields)
        mirror.value = settings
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
            if (!pending[group]) {
                delete inFlight[group]
                follow()
            }
        }
    }

    return {follow, write}
}
