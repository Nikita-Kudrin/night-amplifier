import {ref} from 'vue'
import {tryOnMounted} from './lifecycle'
import {getCredits, getSoftwareLicenses} from './api'
import {useError} from './useError'
import type {ComponentGroup, CreditEntryGroup, NoticeText} from './api.types'

/**
 * One licence answer, loaded on mount: nothing is shown before it, so it is loading from the
 * start. An answer without the core licence has not answered: agreeing to a text never shown
 * is no agreement, so that is an error too.
 */
function useLicenceAnswer<T extends {core_license: string}>(fetch: () => Promise<T>, apply: (answer: T) => void) {
    const {error, loading, setError, withErrorHandling} = useError()
    loading.value = true

    async function load() {
        let coreLicense = ''
        await withErrorHandling(async () => {
            const answer = await fetch()
            coreLicense = answer.core_license
            apply(answer)
        })
        if (!error.value && !coreLicense) setError('The server sent no license text.')
    }

    tryOnMounted(() => void load())

    return {loading, error, load}
}

/** The EULA gate's texts: the core licence and the third-party notice whole. */
export function useSoftwareLicenses() {
    const coreTitle = ref('')
    const coreLicense = ref('')
    const thirdPartyLicenses = ref('')
    const state = useLicenceAnswer(getSoftwareLicenses, (answer) => {
        coreTitle.value = answer.core_title
        coreLicense.value = answer.core_license
        thirdPartyLicenses.value = answer.third_party_licenses
    })
    return {coreTitle, coreLicense, thirdPartyLicenses, ...state}
}

/**
 * About's answer: the build's version, the core licence, the Credits cards and the rest of
 * the notice by component. Never the notice whole, which only the EULA gate shows.
 */
export function useCredits() {
    const version = ref('')
    const coreTitle = ref('')
    const coreLicense = ref('')
    const credits = ref<CreditEntryGroup[]>([])
    const others = ref<ComponentGroup[]>([])
    const notes = ref<number[]>([])
    const texts = ref<NoticeText[]>([])
    const state = useLicenceAnswer(getCredits, (answer) => {
        version.value = answer.version
        coreTitle.value = answer.core_title
        coreLicense.value = answer.core_license
        credits.value = answer.credits
        others.value = answer.others
        notes.value = answer.notes
        texts.value = answer.texts
    })
    return {version, coreTitle, coreLicense, credits, others, notes, texts, ...state}
}
