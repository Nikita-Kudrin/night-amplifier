import {describe, expect, it} from 'vitest'
import {createPinch} from './pinch'

const fingers = (spread: number, x = 0) => [{clientX: x, clientY: 0}, {clientX: x + spread, clientY: 0}]

describe('createPinch', () => {
    it('measures the zoom and the middle\'s move from its anchor', () => {
        const pinch = createPinch(10, () => 'view')
        pinch.start(fingers(100))
        expect(pinch.move(fingers(150, 50))).toEqual({
            ratio: 1.5, from: {x: 50, y: 0}, to: {x: 125, y: 0}, view: 'view',
        })
    })

    it('anchors on the first move with the fingers apart, reading the view then', () => {
        let view = 'landed'
        const pinch = createPinch(10, () => view)
        pinch.start(fingers(0))
        expect(pinch.move(fingers(5))).toBeNull()
        view = 'parted'
        expect(pinch.move(fingers(20))).toMatchObject({ratio: 1, view: 'parted'})
        expect(pinch.move(fingers(40))?.ratio).toBe(2)
    })

    it('starts again from the next move once ended', () => {
        const pinch = createPinch(10, () => null)
        pinch.start(fingers(100))
        pinch.end()
        expect(pinch.move(fingers(200))?.ratio).toBe(1)
    })
})
