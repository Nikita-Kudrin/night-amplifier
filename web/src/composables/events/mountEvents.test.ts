import {describe, expect, it} from 'vitest'
import {createMountEvents, NO_MOUNT, outcomeText} from './mountEvents'
import {serverEvent} from '../../test/eventStream'
import type {GotoOutcome, MountStatus} from '../api.types'

const status = (fields: Partial<MountStatus>) => serverEvent('mount_status', {status: {...NO_MOUNT, ...fields}})
const run = {phase: 'slewing', correction: 0, max_corrections: 3, remaining_deg: 12} as const

describe('the mount events', () => {
    it('follow the slew and the wait for a solve', () => {
        const {handlers, state} = createMountEvents()
        handlers.mount_status(status({run}))
        expect([state.isSlewing.value, state.isGoingTo.value]).toEqual([true, true])
        handlers.mount_status(status({run: {...run, phase: 'checking'}}))
        expect([state.isSlewing.value, state.isGoingTo.value]).toEqual([false, true])
        handlers.mount_status(status({outcome: {kind: 'centred'}}))
        expect([state.isSlewing.value, state.isGoingTo.value]).toEqual([false, false])
    })

    it('keep a dismissed outcome away until another GoTo ends', () => {
        const {handlers, state} = createMountEvents()
        const outcome: GotoOutcome = {kind: 'failed', reason: 'The telescope is parked: unpark it first'}
        handlers.mount_status(status({outcome}))
        expect(state.gotoOutcome.value).toEqual(outcome)

        state.dismissGotoOutcome()
        handlers.mount_status(status({outcome, position: {ra_degrees: 1, dec_degrees: 2}}))
        expect(state.gotoOutcome.value).toBeNull()

        handlers.mount_status(status({run}))
        handlers.mount_status(status({outcome}))
        expect(state.gotoOutcome.value).toEqual(outcome)
    })

    // A target refused outright starts no run: the server blanks the last outcome instead.
    it('show a dismissed refusal again when the same target is refused again', () => {
        const {handlers, state} = createMountEvents()
        const outcome: GotoOutcome = {kind: 'failed', reason: 'The telescope is parked: unpark it first'}
        handlers.mount_status(status({outcome}))
        state.dismissGotoOutcome()
        handlers.mount_status(status({}))
        handlers.mount_status(status({outcome}))
        expect(state.gotoOutcome.value).toEqual(outcome)
    })

    it('say how a GoTo ended, but not one the observer stopped', () => {
        expect(outcomeText({kind: 'off_target', error_deg: 0.42, reason: 'align the telescope first'}))
            .toBe('Off target by 0.4°: align the telescope first')
        expect(outcomeText({kind: 'arrived', reason: 'not checked: no camera is running'})).toContain('no camera')
        expect(outcomeText({kind: 'stopped'})).toBeNull()
    })
})
