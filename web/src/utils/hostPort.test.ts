import {formatHostPort, INDI_DEFAULT_PORT, parseHostPort} from './hostPort'

describe('parseHostPort', () => {
    it.each([
        ['stellarmate.local', {host: 'stellarmate.local', port: INDI_DEFAULT_PORT}],
        ['10.0.0.5:7625', {host: '10.0.0.5', port: 7625}],
        ['  pi.lan:7624  ', {host: 'pi.lan', port: 7624}],
        ['[::1]:7700', {host: '::1', port: 7700}],
        ['[fe80::2]', {host: 'fe80::2', port: INDI_DEFAULT_PORT}],
        ['fe80::2', {host: 'fe80::2', port: INDI_DEFAULT_PORT}],
    ])('reads %j', (typed, expected) => {
        expect(parseHostPort(typed)).toEqual(expected)
    })

    it.each(['', '   ', ':7624', 'pi:0', 'pi:65536', 'pi:abc', 'pi:', 'pi:76.5', '[::1]:x'])(
        'refuses %j rather than guess',
        (typed) => {
            expect(parseHostPort(typed)).toHaveProperty('error')
        },
    )
})

describe('formatHostPort', () => {
    it('brackets an IPv6 address so its port reads apart', () => {
        expect(formatHostPort('pi.lan', 7624)).toBe('pi.lan:7624')
        expect(formatHostPort('::1', 7624)).toBe('[::1]:7624')
    })

    it('reads back what it wrote', () => {
        for (const [host, port] of [['pi.lan', 7625], ['::1', 7624]] as const) {
            expect(parseHostPort(formatHostPort(host, port))).toEqual({host, port})
        }
    })
})
