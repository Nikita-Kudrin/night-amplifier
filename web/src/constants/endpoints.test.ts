import {eyepieceStreamEndpoint, isEyepiecePage, liveStreamEndpoint, PAGES, WS} from './endpoints'

describe('endpoints', () => {
    it("names `/`'s socket per camera", () => {
        expect(liveStreamEndpoint('main')).toBe(WS.STREAM)
        expect(liveStreamEndpoint('guide')).toBe('/ws/stream?source=guide')
    })

    it('gives `/eyepiece` the lossless socket and `/guest` JPEG', () => {
        expect(eyepieceStreamEndpoint(PAGES.EYEPIECE)).toBe('/ws/eyepiece')
        expect(eyepieceStreamEndpoint(PAGES.GUEST)).toBe('/ws/guest')
    })

    it('recognises both viewer pages and nothing else', () => {
        expect(isEyepiecePage('/guest')).toBe(true)
        expect(isEyepiecePage('/eyepiece')).toBe(true)
        expect(isEyepiecePage('/')).toBe(false)
        expect(isEyepiecePage('/guest/extra')).toBe(false)
        // The old `/eyepiece_quality` is now `/eyepiece`, with no redirect: it opens the operator's page.
        expect(isEyepiecePage('/eyepiece_quality')).toBe(false)
    })
})
