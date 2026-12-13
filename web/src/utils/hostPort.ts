/** The port an INDI server listens on unless told otherwise. */
export const INDI_DEFAULT_PORT = 7624

export interface HostPort {
    host: string
    port: number
}

/**
 * `host`, `host:port`, `[v6]:port` or a bare IPv6 address, as typed. A missing port is
 * the INDI default; a port outside 1-65535 or not a whole number is an error, never a guess.
 */
export function parseHostPort(text: string): HostPort | {error: string} {
    const typed = text.trim()
    if (!typed) return {error: 'Enter a host, or host:port'}

    const bracketed = /^\[([^\]]+)\](?::(.*))?$/.exec(typed)
    if (bracketed) return withPort(bracketed[1] ?? '', bracketed[2])

    const colons = typed.split(':').length - 1
    if (colons > 1) return withPort(typed, undefined)
    const [host = '', port] = typed.split(':')
    return withPort(host, port)
}

function withPort(host: string, port: string | undefined): HostPort | {error: string} {
    if (!host.trim()) return {error: 'Enter a host before the port'}
    if (port === undefined) return {host: host.trim(), port: INDI_DEFAULT_PORT}
    const number = /^\d+$/.test(port) ? Number(port) : NaN
    if (!Number.isInteger(number) || number < 1 || number > 65535) {
        return {error: 'The port must be a number from 1 to 65535'}
    }
    return {host: host.trim(), port: number}
}

/** How a server is shown: an IPv6 address in brackets, so its port reads apart. */
export function formatHostPort(host: string, port: number): string {
    return host.includes(':') ? `[${host}]:${port}` : `${host}:${port}`
}
