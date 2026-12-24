import {touchCenter, touchDistance} from './viewGeometry'
import type {Point, Touches} from './viewGeometry'

/** A pinch as it stands: the zoom since it was anchored, and where its middle was then and is now. */
export interface PinchMove<V> {
    ratio: number
    from: Point
    to: Point
    /** What `view()` was when the pinch was anchored. */
    view: V
}

/**
 * A two-finger pinch. Its zoom is the ratio of the fingers' spread to what it was at the
 * anchor, so it is anchored only once they are `minSpread` px apart: fingers landing on one
 * point made that ratio infinite, or 0/0. `view()` is read at the anchor.
 */
export function createPinch<V>(minSpread: number, view: () => V) {
    let anchor: {spread: number; centre: Point; view: V} | null = null

    function start(touches: Touches) {
        const spread = touchDistance(touches)
        anchor = spread >= minSpread ? {spread, centre: touchCenter(touches), view: view()} : null
    }

    /** `null` until it is anchored, which a move does as soon as the fingers have parted. */
    function move(touches: Touches): PinchMove<V> | null {
        if (!anchor) start(touches)
        if (!anchor) return null
        return {ratio: touchDistance(touches) / anchor.spread, from: anchor.centre, to: touchCenter(touches), view: anchor.view}
    }

    /** Drops the anchor; the next move of two fingers takes a new one. */
    function end() {
        anchor = null
    }

    return {start, move, end}
}
