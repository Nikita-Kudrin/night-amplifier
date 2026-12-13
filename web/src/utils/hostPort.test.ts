import {formatHostPort, INDI_DEFAULT_PORT, parseHostPort} from './hostPort'

const LONGEST_NAME = `${'a'.repeat(63)}.${'b'.repeat(63)}.${'c'.repeat(63)}.${'d'.repeat(61)}`

/** The IPv6 cases come from Rust's `Ipv6Addr` (`is_valid_indi_host`'s test holds the server to them). */
describe('parseHostPort', () => {
    it.each([
        ['stellarmate.local', {host: 'stellarmate.local', port: INDI_DEFAULT_PORT}],
        ['10.0.0.5:7625', {host: '10.0.0.5', port: 7625}],
        ['  pi.lan:7624  ', {host: 'pi.lan', port: 7624}],
        ['[::1]:7700', {host: '::1', port: 7700}],
        ['[fe80::2]', {host: 'fe80::2', port: INDI_DEFAULT_PORT}],
        ['fe80::2', {host: 'fe80::2', port: INDI_DEFAULT_PORT}],
        ['fe80::1%eth0', {host: 'fe80::1%eth0', port: INDI_DEFAULT_PORT}],
        ['[fe80::1%en0.1]:7625', {host: 'fe80::1%en0.1', port: 7625}],
        ['[::ffff:10.0.0.5]:7624', {host: '::ffff:10.0.0.5', port: 7624}],
        ['pi.lan.:7624', {host: 'pi.lan.', port: 7624}],
        ['my_pi-4', {host: 'my_pi-4', port: INDI_DEFAULT_PORT}],
        [LONGEST_NAME, {host: LONGEST_NAME, port: INDI_DEFAULT_PORT}],
        ['::', {host: '::', port: INDI_DEFAULT_PORT}],
        ['1:2:3:4:5:6:7:8', {host: '1:2:3:4:5:6:7:8', port: INDI_DEFAULT_PORT}],
        ['1:2:3:4:5:6:7::', {host: '1:2:3:4:5:6:7::', port: INDI_DEFAULT_PORT}],
        ['[1:2:3:4:5:6:1.2.3.4]:7625', {host: '1:2:3:4:5:6:1.2.3.4', port: 7625}],
    ])('reads %j', (typed, expected) => {
        expect(parseHostPort(typed)).toEqual(expected)
    })

    it.each(['', '   ', ':7624', 'pi:0', 'pi:65536', 'pi:abc', 'pi:', 'pi:76.5', '[::1]:x', '[]:7624'])(
        'refuses %j rather than guess',
        (typed) => {
            expect(parseHostPort(typed)).toHaveProperty('error')
        },
    )

    it.each(['indi://pi:7624', 'http://pi', 'tcp://[::1]:7624'])('asks for %j without its scheme', (typed) => {
        expect(parseHostPort(typed)).toEqual({error: 'Enter a host without a scheme (e.g. pi.lan:7624)'})
    })

    it.each([
        'pi:lan:7624', 'pi:7624:', '[]', '[ ]', '[::1]x', '[pi.lan]:7624', '[::1', 'fe80::1%', 'fe80::1%eth 0',
        'fe80::g', 'a:b:c', ':::', '1::2::3', '1:2:3:4:5:6:7:8:9', '12345::', '::ffff:01.2.3.4', '1:2:3:4:5:6:7::8',
        '1:2:3:4:5:6::1.2.3.4', '1.2.3.4::', 'pi lan', 'pi lan:7624', 'pi :7624', 'pi/x', 'user@pi', 'pi..lan', '.pi', 'pi.lan..', 'pi!',
        `${LONGEST_NAME}d`,
    ])('refuses %j as a host', (typed) => {
        expect(parseHostPort(typed)).toEqual({error: 'Not a valid host name or address'})
    })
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
