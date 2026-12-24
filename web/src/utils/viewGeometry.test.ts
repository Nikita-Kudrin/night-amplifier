import {clamp, fitScale, offsetBounds, touchCenter, touchDistance, zoomedOffset} from './viewGeometry'

const touch = (clientX: number, clientY: number) => ({clientX, clientY})

describe('viewGeometry', () => {
    it('clamps into a range', () => {
        expect(clamp(5, 0, 2)).toBe(2)
        expect(clamp(-1, 0, 2)).toBe(0)
        expect(clamp(1.5, 0, 2)).toBe(1.5)
    })

    it('fits by the tighter side and never enlarges', () => {
        expect(fitScale({width: 800, height: 600}, 1600, 600)).toBe(0.5)
        expect(fitScale({width: 800, height: 600}, 400, 300)).toBe(1)
        expect(fitScale({width: 800, height: 600}, 1600, 1200, 0.95)).toBeCloseTo(0.475)
    })

    it('measures and centres a pinch', () => {
        const touches = [touch(0, 0), touch(30, 40)]
        expect(touchDistance(touches)).toBe(50)
        expect(touchCenter(touches)).toEqual({x: 15, y: 20})
        expect(touchCenter([touch(7, 9)])).toEqual({x: 7, y: 9})
    })

    it('zooms about a point, or carries it to another', () => {
        // Under (100, 50) lies image point (90, 40) of a view offset by (10, 10).
        expect(zoomedOffset({x: 10, y: 10}, 2, {x: 100, y: 50})).toEqual({x: -80, y: -30})
        expect(zoomedOffset({x: 10, y: 10}, 2, {x: 100, y: 50}, {x: 120, y: 50})).toEqual({x: -60, y: -30})
    })

    it('reads an element\'s offset box', () => {
        const element = {offsetLeft: 10, offsetTop: 175, offsetWidth: 800, offsetHeight: 450}
        expect(offsetBounds(element)).toEqual({left: 10, top: 175, width: 800, height: 450})
    })
})
