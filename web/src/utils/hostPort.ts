/** The port an INDI server listens on unless told otherwise. */
export const INDI_DEFAULT_PORT = 7624

export interface HostPort {
    host: string
    port: number
}

const INVALID_HOST = 'Not a valid host name or address'

/** Dot-separated labels, one trailing dot allowed: a host name or an IPv4 address. */
const HOST_NAME = /^[A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)*\.?$/
const HOST_NAME_MAX = 253
const HEX_GROUP = /^[0-9A-Fa-f]{1,4}$/
const OCTET = /^(?:0|[1-9]\d{0,2})$/
const ZONE = /^[A-Za-z0-9_.-]+$/

const isIpv4 = (text: string) => {
    const octets = text.split('.')
    return octets.length === 4 && octets.every((octet) => OCTET.test(octet) && Number(octet) <= 255)
}

/**
 * An IPv6 address as Rust's `Ipv6Addr` parses it, which the server checks with: eight
 * groups, or fewer around one `::` standing for at least one; a dotted IPv4 tail counts as
 * two. `a:b:c` passed a looser shape here and was refused by the server.
 */
function isIpv6(host: string): boolean {
    const [address = '', zone, ...more] = host.split('%')
    if (more.length > 0 || (zone !== undefined && !ZONE.test(zone))) return false
    const halves = address.split('::')
    if (halves.length > 2) return false
    const groups = halves.flatMap((half) => (half === '' ? [] : half.split(':')))
    const ipv4Tail = (halves.at(-1) ?? '').split(':').at(-1)?.includes('.') ?? false
    if (ipv4Tail && !isIpv4(groups.pop() ?? '')) return false
    if (!groups.every((group) => HEX_GROUP.test(group))) return false
    const slots = groups.length + (ipv4Tail ? 2 : 0)
    return halves.length === 2 ? slots <= 7 : slots === 8
}

const isHostName = (host: string) => host.length <= HOST_NAME_MAX && HOST_NAME.test(host)

/**
 * `host`, `host:port`, `[v6]`, `[v6]:port` or a bare IPv6 address, as typed. A missing port is
 * the INDI default; a port outside 1-65535 or not a whole number is an error, never a guess,
 * and so is a host of any other shape (a scheme, a space, a path, empty brackets).
 */
export function parseHostPort(text: string): HostPort | {error: string} {
    const typed = text.trim()
    if (!typed) return {error: 'Enter a host, or host:port'}
    if (typed.includes('://')) return {error: 'Enter a host without a scheme (e.g. pi.lan:7624)'}

    const bracketed = /^\[(.*)\](?::(.*))?$/.exec(typed)
    if (bracketed) return withPort(bracketed[1] ?? '', bracketed[2], isIpv6)

    const colons = typed.split(':').length - 1
    if (colons > 1) return withPort(typed, undefined, isIpv6)
    const [host = '', port] = typed.split(':')
    return withPort(host, port, isHostName)
}

function withPort(host: string, port: string | undefined, valid: (host: string) => boolean): HostPort | {error: string} {
    if (!host && port !== undefined) return {error: 'Enter a host before the port'}
    if (!valid(host)) return {error: INVALID_HOST}
    if (port === undefined) return {host, port: INDI_DEFAULT_PORT}
    const number = /^\d+$/.test(port) ? Number(port) : NaN
    if (!Number.isInteger(number) || number < 1 || number > 65535) {
        return {error: 'The port must be a number from 1 to 65535'}
    }
    return {host, port: number}
}

/** How a server is shown: an IPv6 address in brackets, so its port reads apart. */
export function formatHostPort(host: string, port: number): string {
    return host.includes(':') ? `[${host}]:${port}` : `${host}:${port}`
}
