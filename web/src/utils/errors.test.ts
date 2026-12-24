import {errorMessage} from './errors'

describe('errorMessage', () => {
    it('reads the message of an error, or of what looks like one', () => {
        expect(errorMessage(new Error('Cooler busy'))).toBe('Cooler busy')
        expect(errorMessage({message: 'refused'})).toBe('refused')
    })

    it.each([null, undefined, 'offline', new Error(''), {message: 3}])('falls back for %j', (error) => {
        expect(errorMessage(error)).toBe('An error occurred')
        expect(errorMessage(error, 'Download failed')).toBe('Download failed')
    })
})
